use super::*;

pub(super) fn host_call(engine: &mut Engine, label: &[u8], result: &mut ScenarioResult) {
    let title = engine.script_running("scenario_start.txt");
    let task = if title { "es.IDSubTask" } else { "es.IDBtnTask" };
    match engine.call_task_at_label(task, label) {
        Ok(true) => {}
        Ok(false) => result
            .labels_missing
            .push(format!("{} (task `{task}` does not exist)", display_label(label))),
        Err(error) => result.labels_missing.push(format!("{}: {error}", display_label(label))),
    }
}

pub(super) fn take_audit(
    engine: &mut Engine,
    name: &'static str,
    anchor: Option<&'static str>,
    diags: &mut BTreeMap<String, DiagAgg>,
) -> Audit {
    let report = engine.last_report().clone();
    let (resident_bytes, evicted) = engine.texture_cache_bytes();
    let summary = engine.frame_op_summary(0);
    let (image_log, copy_log, layer_nodes) = summary
        .as_ref()
        .map_or((0, 0, 0), |s| (s.image_log_len, s.copy_log_len, s.layer_nodes));
    for (diag, count) in engine.take_frame_diag_totals() {
        let key = format!("{}:{}", diag.command, diag.code);
        let entry = diags.entry(key).or_insert_with(|| DiagAgg {
            severity: diag.severity.to_string(),
            count: 0,
            sample: diag.detail.clone(),
        });
        entry.count = entry.count.saturating_add(count);
        if entry.sample.is_empty() {
            entry.sample = diag.detail.clone();
        }
    }
    for diag in engine.take_diags() {
        let key = format!("vm:{}", diag.code);
        let entry = diags.entry(key).or_insert_with(|| DiagAgg {
            severity: diag.severity.as_str().to_string(),
            count: 0,
            sample: diag.detail.clone(),
        });
        entry.count = entry.count.saturating_add(1);
    }
    Audit {
        name,
        anchor,
        frame: report.frame,
        layers: report.layers,
        nodes: layer_nodes,
        ops: report.ops,
        active: report.active_layers,
        visible: report.visible,
        tasks: engine.live_tasks(),
        resident_bytes,
        evicted,
        textures: engine.textures_cached(),
        image_log,
        copy_log,
        position: engine
            .current_position()
            .map(|(script, pc, task)| format!("{script}@{pc} [{task}]")),
    }
}

pub(super) fn run_scenario(root: &Path, def: &Scenario, opts: &Options) -> ScenarioResult {
    println!("\n== {} ==", def.name);
    let started = Instant::now();
    let save_dir = opts.out.join("save").join(def.name);
    let _ = std::fs::remove_dir_all(&save_dir);
    let gpu_context = if opts.gpu {
        Some(
            yu_render::wgpu::GpuContext::new(&yu_render::wgpu::DeviceOptions {
                backends: Some(wgpu::Backends::GL | wgpu::Backends::METAL),
                ..Default::default()
            })
            .map_err(|error| format!("create wgpu context failed: {error}"))
            .expect("failed to create the GPU context"),
        )
    } else {
        None
    };
    let mut engine = create_engine_at(root, &save_dir, None, gpu_context, opts.true_names, Some(opts.clock))
        .expect("failed to create the engine");
    engine.set_pump_cap(opts.pump_cap);
    engine.set_unfused(opts.unfused);
    if opts.graphics_profile {
        engine.enable_graphics_profile();
    }
    if opts.native_profile {
        engine.set_command_profile(false);
        engine.set_native_profile(true);
    }
    if let Some(renderer) = engine.wgpu_renderer_mut() {
        renderer.set_render_timing(opts.render_profile);
    }
    let mut result = ScenarioResult::new(def.name);
    for def in &def.steps {
        run_action(&mut engine, def, &mut result, opts);
    }
    result.wall_s = started.elapsed().as_secs_f64();
    result.aot = engine.aot_stats();
    result.path_intern = engine
        .gfx_state()
        .map(|state| state.path_intern_stats())
        .unwrap_or_default();
    if opts.native_profile {
        result.check_native_profiles();
    }
    result.opcode_hits = engine.command_hits().to_vec();
    let logical = result.opcode_hits.iter().sum::<u64>();
    let classified = result.aot.logical_commands();
    if logical != classified {
        result.find(
            Level::Critical,
            "scenario",
            "command-accounting",
            format!("{logical} opcode hits, {classified} classified commands"),
        );
    }
    println!("  AOT: {:?}", result.aot);
    for profile in &result.profiles {
        let top: Vec<String> = profile
            .rows
            .iter()
            .take(4)
            .map(|(name, hits, ns)| format!("{name} {:.0}ms/{}", *ns as f64 / 1e6, hits))
            .collect();
        println!(
            "  profile {:<14} vm={:.0}ms  {}",
            profile.step,
            profile.total_ns as f64 / 1e6,
            top.join(", ")
        );
        for (command, script, pc, hits) in profile.sites.iter().take(4) {
            println!("    site s{script}@{pc} {command} ×{hits}");
        }
    }
    evaluate_audits(&mut result);
    let missing = result.labels_missing.clone();
    for label in missing {
        result.find(
            Level::Info,
            "label",
            "label-missing",
            format!("entry label missed: {label}"),
        );
    }
    result
}

pub(super) fn percentile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        0.0
    } else {
        sorted[((sorted.len() - 1) as f64 * q) as usize]
    }
}

pub(super) struct Overall {
    pub(super) frames: usize,
    pub(super) p50: f64,
    pub(super) p95: f64,
    pub(super) p99: f64,
    pub(super) max: f64,
}

pub(super) fn overall(result: &ScenarioResult) -> Overall {
    let mut sorted: Vec<f64> = result
        .times
        .iter()
        .filter(|(warm, _)| !*warm)
        .map(|(_, ms)| *ms)
        .collect();
    if sorted.is_empty() {
        sorted = result.times.iter().map(|(_, ms)| *ms).collect();
    }
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    Overall {
        frames: sorted.len(),
        p50: percentile(&sorted, 0.5),
        p95: percentile(&sorted, 0.95),
        p99: percentile(&sorted, 0.99),
        max: sorted.last().copied().unwrap_or(0.0),
    }
}
