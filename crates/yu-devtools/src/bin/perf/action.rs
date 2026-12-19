use super::*;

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
        stats.name,
        stats.warm,
        wall_ms,
        build_ms,
        preload_ms,
        engine,
    );
}

pub(super) fn run_action(engine: &mut Engine, def: &StepDef, result: &mut ScenarioResult, opts: &Options) {
    let action = &def.action;
    match action {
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
        _ => {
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
            match action {
                Action::Wait { frames, .. } => {
                    for _ in 0..*frames {
                        tick_sample(engine, &mut stats, result);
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
                        tick_sample(engine, &mut stats, result);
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
                        tick_sample(engine, &mut stats, result);
                        engine.set_input("MOUSE_L", false);
                        for _ in 1..frames_each {
                            tick_sample(engine, &mut stats, result);
                        }
                    }
                }
                Action::Hover {
                    points, frames_each, ..
                } => {
                    for point in points.iter() {
                        engine.set_cursor(point.0, point.1);
                        for _ in 0..*frames_each {
                            tick_sample(engine, &mut stats, result);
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
                        tick_sample(engine, &mut stats, result);
                    }
                }
                Action::Hold { button, frames, .. } => {
                    engine.set_input(button, true);
                    for _ in 0..*frames {
                        tick_sample(engine, &mut stats, result);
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
                        tick_sample(engine, &mut stats, result);
                    }
                    engine.set_input("MOUSE_L", false);
                    engine.set_input(button, false);
                }
                Action::Call { label, frames, .. } => {
                    host_call(engine, label, result);
                    for i in 0..*frames {
                        tick_sample(engine, &mut stats, result);
                        if profiling && i + 1 == profile_frames {
                            engine.set_command_profile(false);
                        }
                    }
                }
                Action::Shot { .. } | Action::Audit { .. } | Action::Jump { .. } => unreachable!(),
            }
            if profiling {
                engine.set_command_profile(false);
                let (rows, total_ns) = engine.take_command_profile(10);
                let sites = engine.take_profile_sites(if opts.aot_profile { usize::MAX } else { 12 });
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
    }
}

pub(super) fn step_name(action: &Action) -> &'static str {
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
