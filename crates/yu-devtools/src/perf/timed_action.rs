use yu_engine::engine::Engine;

use crate::perf::action::step_name;
use crate::perf::action::tick_sample;
use crate::perf::checks::step::evaluate_step;
use crate::perf::exec::host_call;
use crate::perf::options::Options;
use crate::perf::plan::Action;
use crate::perf::plan::StepDef;
use crate::perf::result::Level;
use crate::perf::result::ScenarioResult;
use crate::perf::result::VmProfile;
use crate::perf::stats::StepStats;
use crate::perf::stats::glyph_snap;
use crate::perf::stats::varact_snap;

pub(super) fn run_timed_action(
    engine: &mut Engine,
    def: &StepDef,
    result: &mut ScenarioResult,
    opts: &Options,
    action: &Action,
) {
    let start_frame = engine.last_report().frame;
    let glyph0 = glyph_snap(engine);
    let varact0 = varact_snap(engine);
    let mut stats = StepStats::new(step_name(action), def.warm, def.transition, start_frame);
    let profiling = opts.aot_profile
        || opts.vm_profile
            && (matches!(action, Action::Call { .. }) || std::env::var_os("EUPHORIA_PROFILE_ALL").is_some());

    let profile_frames = if opts.aot_profile { u32::MAX } else { 3 };
    if profiling {
        engine.set_command_profile(true);
        engine.set_command_profile_sample(1);
    }
    run_input_action(engine, action, &mut stats, result, profiling, profile_frames);
    if profiling {
        engine.set_command_profile(false);
        let Some((rows, total_ns)) = engine.take_command_profile(10) else {
            return;
        };
        let sites = engine
            .take_profile_sites(if opts.aot_profile { usize::MAX } else { 12 })
            .unwrap_or_default();
        result.profiles.push(VmProfile {
            step: stats.name,
            total_ns,
            rows,
            sites,
        });
    }
    let finished = stats.finish(glyph0, glyph_snap(engine), varact0, varact_snap(engine));
    if opts.gpu {
        let p = finished.mean_phase_ms;
        println!(
            "    render phases (mean ms): plan={:.3} encode={:.3} submit_or_readback={:.3} tail={:.3}",
            p[0], p[1], p[2], p[3]
        );
    }
    evaluate_step(result, &finished, opts.strict_transitions);
    println!(
        "  {:<18} n={:<5} p50={:>6.2} p90={:>7.2} p99={:>7.2} max={:>8.2} \
         cmd={:<7} maxcmd={:<7} ops={:<5} layers={:<5} vm={:<6.2} build={:<6.2} render={:<6.2} \
         glyph=-{}/+{}(ev{},n{}) va={}",
        finished.name,
        finished.frames,
        finished.p50_ms,
        finished.p90_ms,
        finished.p99_ms,
        finished.max_ms,
        finished.commands,
        finished.max_commands,
        finished.max_ops,
        finished.max_layers,
        finished.mean_vm_ms,
        finished.mean_build_ms,
        finished.mean_render_ms,
        finished.glyph_misses,
        finished.glyph_insertions,
        finished.glyph_evictions,
        finished.glyph_entries,
        finished.varact_ops
    );
    if opts.native_profile {
        match engine.take_native_profile() {
            Some(sample) => result.native_profiles.push((finished.name, sample)),
            None => result.find(
                Level::Critical,
                finished.name,
                "native-accounting",
                "native counters unavailable".into(),
            ),
        }
    }
    result.steps.push(finished);
}

fn run_input_action(
    engine: &mut Engine,
    action: &Action,
    stats: &mut StepStats,
    result: &mut ScenarioResult,
    profiling: bool,
    profile_frames: u32,
) {
    match action {
        Action::Wait { frames, .. } => {
            for _ in 0..*frames {
                tick_sample(engine, stats, result);
            }
        }
        Action::Click {
            frames, every, x, y, ..
        } => {
            let every = (*every).max(2);
            for i in 0..*frames {
                if i % every == 0 {
                    engine.set_cursor(*x, *y);
                    engine.set_input("MOUSE_L", true);
                } else if i % every == 1 {
                    engine.set_input("MOUSE_L", false);
                }
                tick_sample(engine, stats, result);
                if profiling && i + 1 == profile_frames {
                    engine.set_command_profile(false);
                }
            }
        }
        Action::ClickPoints {
            points, frames_each, ..
        } => {
            let frames_each = (*frames_each).max(2);
            for point in points.iter() {
                engine.set_cursor(point.0, point.1);
                engine.set_input("MOUSE_L", true);
                tick_sample(engine, stats, result);
                engine.set_input("MOUSE_L", false);
                for _ in 1..frames_each {
                    tick_sample(engine, stats, result);
                }
            }
        }
        Action::Hover {
            points, frames_each, ..
        } => {
            for point in points.iter() {
                engine.set_cursor(point.0, point.1);
                for _ in 0..*frames_each {
                    tick_sample(engine, stats, result);
                }
            }
        }
        Action::Wheel {
            frames, every, down, ..
        } => {
            let every = (*every).max(1);
            let button = if *down { "MOUSE_D" } else { "MOUSE_U" };
            for i in 0..*frames {
                if i % every == 0 {
                    engine.pulse_input(button);
                }
                tick_sample(engine, stats, result);
            }
        }
        Action::Hold { button, frames, .. } => {
            engine.set_input(button, true);
            for _ in 0..*frames {
                tick_sample(engine, stats, result);
            }
            engine.set_input(button, false);
        }
        Action::HoldClick {
            button,
            frames,
            every,
            points,
            ..
        } => {
            let every = (*every).max(2);
            let mut point = 0usize;
            engine.set_input(button, true);
            if points.is_empty() {
                engine.set_input(button, true);
            }
            for i in 0..*frames {
                if i % every == 0 && !points.is_empty() {
                    let (x, y) = points[point % points.len()];
                    point += 1;
                    engine.set_cursor(x, y);
                    engine.set_input("MOUSE_L", true);
                } else if i % every == 1 {
                    engine.set_input("MOUSE_L", false);
                }
                tick_sample(engine, stats, result);
            }
            engine.set_input("MOUSE_L", false);
            engine.set_input(button, false);
        }
        Action::Call { label, frames, .. } => {
            host_call(engine, label, result);
            for i in 0..*frames {
                tick_sample(engine, stats, result);
                if profiling && i + 1 == profile_frames {
                    engine.set_command_profile(false);
                }
            }
        }
        Action::Shot { .. } | Action::Audit { .. } | Action::Jump { .. } => unreachable!(),
    }
}
