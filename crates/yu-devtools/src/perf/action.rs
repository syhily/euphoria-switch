use std::time::Instant;

use yu_engine::engine::Engine;

use crate::perf::exec::take_audit;
use crate::perf::options::Options;
use crate::perf::plan::Action;
use crate::perf::plan::StepDef;
use crate::perf::result::ScenarioResult;
use crate::perf::result::SlowObservation;
use crate::perf::stats::StepStats;

pub(super) fn tick_sample(engine: &mut Engine, stats: &mut StepStats, result: &mut ScenarioResult) {
    let wall = Instant::now();
    let out = engine.tick().expect("failed to run a game frame");
    let wall_ms = wall.elapsed().as_secs_f64() * 1000.0;
    let build_ms = engine.frame_build_ms();
    let preload_ms = engine.preload_ms();
    stats.push(&out.report, wall_ms, build_ms, preload_ms);
    stats.observe_render(
        out.report.frame,
        out.report.rendered,
        out.report.render_ms,
        engine.render_phases(),
    );
    if engine.movie_active() {
        stats.movie_frames += 1;
    }
    result.times.push((stats.warm, out.report.ms));
    result.observe_slow(
        &out.report,
        SlowObservation {
            step: stats.name,
            warm: stats.warm,
            wall_ms,
            build_ms,
            preload_ms,
            engine,
        },
    );
}

pub(super) fn run_action(engine: &mut Engine, def: &StepDef, result: &mut ScenarioResult, opts: &Options) {
    match &def.action {
        Action::Jump { script, pc, .. } => {
            let mut candidates: Vec<String> = Vec::new();
            if let Some((_, _, task)) = engine.current_position() {
                candidates.push(task);
            }
            candidates.push("SYSTEM".to_string());
            for (name, _, _) in engine.task_positions() {
                if !candidates.contains(&name) {
                    candidates.push(name);
                }
            }
            let mut jumped: Option<String> = None;
            for task in &candidates {
                match engine.debug_jump_task(task, *script, *pc) {
                    Ok(true) => {
                        jumped = Some(task.clone());
                        break;
                    }
                    Ok(false) => {}
                    Err(error) => {
                        println!("  jump s{script} pc{pc} -> `{task}` failed: {error}")
                    }
                }
            }
            match jumped {
                Some(task) => {
                    let after = engine
                        .current_position()
                        .map_or_else(String::new, |(s, p, _)| format!("{s}@{p}"));
                    println!("  jump: `{task}` -> s{script} pc{pc} ({after})");
                }
                None => {
                    let names: Vec<&str> = candidates.iter().map(String::as_str).collect();
                    println!("  jump s{script} pc{pc}: no task to jump to ({names:?})");
                    result
                        .labels_missing
                        .push(format!("debug jump s{script} pc{pc}: no task to jump to"));
                }
            }
        }
        Action::Shot { name, file } => {
            if opts.shots {
                let path = opts.out.join(file);
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                match engine.write_png(&path) {
                    Ok(_) => println!("  shot {name}: {}", path.display()),
                    Err(error) => println!("  shot {name} failed: {error}"),
                }
            }
        }
        Action::Audit { name, anchor } => {
            let audit = take_audit(engine, name, *anchor, &mut result.diags);
            println!(
                "  audit {name}: frame={} layers={} nodes={} ops={} active={} tasks={} resident={:.1}MB evicted={} img={} copy={}",
                audit.frame,
                audit.layers,
                audit.nodes,
                audit.ops,
                audit.active,
                audit.tasks,
                audit.resident_bytes as f64 / (1024.0 * 1024.0),
                audit.evicted,
                audit.image_log,
                audit.copy_log
            );
            result.audits.push(audit);
        }
        action => crate::perf::timed_action::run_timed_action(engine, def, result, opts, action),
    }
}

pub(crate) fn step_name(action: &Action) -> &'static str {
    match action {
        Action::Wait { name, .. }
        | Action::Click { name, .. }
        | Action::ClickPoints { name, .. }
        | Action::Hover { name, .. }
        | Action::Wheel { name, .. }
        | Action::Hold { name, .. }
        | Action::HoldClick { name, .. }
        | Action::Call { name, .. }
        | Action::Jump { name, .. }
        | Action::Shot { name, .. }
        | Action::Audit { name, .. } => name,
    }
}
