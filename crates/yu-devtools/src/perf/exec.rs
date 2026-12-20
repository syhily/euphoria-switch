use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

use yu_engine::engine::Engine;
use yu_host::create_engine_at;

use super::action::run_action;
use super::checks::audits::evaluate_audits;
use super::options::Options;
use super::plan::Scenario;
use super::result::Audit;
use super::result::DiagAgg;
use super::result::Level;
use super::result::ScenarioResult;
use super::result::display_label;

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
            entry.sample.clone_from(&diag.detail);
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
    if def.name == super::scenario::VM_TASK_LOOP_NAME {
        run_vm_task_loop(&mut engine, opts, &mut result);
    } else {
        for def in &def.steps {
            run_action(&mut engine, def, &mut result, opts);
        }
    }
    result.wall_s = started.elapsed().as_secs_f64();
    result.aot = engine.aot_stats();
    result.path_intern = engine.gfx_state().map_or_default(|state| state.path_intern_stats());
    if opts.native_profile {
        result.check_native_profiles();
    }
    result.opcode_hits = engine.command_hits().unwrap_or(&[]).to_vec();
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

fn run_vm_task_loop(engine: &mut Engine, opts: &Options, result: &mut ScenarioResult) {
    use std::collections::BTreeMap;
    use std::io::Write;

    use super::action::tick_sample;
    use super::stats::StepStats;

    let frames: u64 = std::env::var("EUPHORIA_VM_FRAMES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let excluded: Vec<u16> = std::env::var("EUPHORIA_VM_STORE_EXCLUDE").map_or_else(
        |_| Vec::new(),
        |s| s.split(',').filter_map(|p| p.trim().parse().ok()).collect(),
    );
    if std::env::var_os("EUPHORIA_VM_NO_CMD_TRACE").is_none() {
        let trace_path = std::env::var_os("EUPHORIA_VM_TRACE")
            .map_or_else(|| opts.out.join("vm_trace.jsonl"), std::path::PathBuf::from);
        engine.set_vm_compact_trace(Some(&trace_path), &excluded);
    }

    let mut timeline: BTreeMap<u64, Vec<(String, String, String)>> = BTreeMap::new();
    if let Some(path) = std::env::var_os("EUPHORIA_VM_TIMELINE") {
        let text = std::fs::read_to_string(path).expect("read VM input timeline");
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let cols: Vec<&str> = line.split('\t').collect();
            let frame: u64 = cols[0].parse().expect("timeline frame number");
            timeline.entry(frame).or_default().push((
                cols[1].to_string(),
                cols.get(2).copied().unwrap_or("").to_string(),
                cols.get(3).copied().unwrap_or("").to_string(),
            ));
        }
    }
    let frame_dir = opts.out.join("vm_frames");
    std::fs::create_dir_all(&frame_dir).expect("create vm_frames directory");
    let mut frames_meta = Vec::new();
    let mut stopped_by_limit = false;
    for frame in 0..frames {
        if let Some(events) = timeline.get(&frame) {
            for (op, a, b) in events {
                match op.as_str() {
                    "cursor" => {
                        let x: i64 = a.parse().expect("cursor x");
                        let y: i64 = b.parse().expect("cursor y");
                        engine.set_cursor(x, y);
                    }
                    "down" => engine.set_input(a, true),
                    "up" => engine.set_input(a, false),
                    "pulse" => engine.pulse_input(a),
                    other => panic!("unknown timeline op {other}"),
                }
            }
        }
        let mut stats = StepStats::new("vm-loop", true, false, frame);
        tick_sample(engine, &mut stats, result);
        let tasks = engine.task_positions();
        let mut tj = String::from("[");
        for (i, (name, script, pc)) in tasks.iter().enumerate() {
            if i > 0 {
                tj.push(',');
            }
            tj.push_str(&format!("[{name:?},{script},{pc}]"));
        }
        tj.push(']');
        let last_frame = frame + 1 == frames;
        if last_frame || std::env::var_os("EUPHORIA_VM_DUMP_EVERY_FRAME").is_some() {
            let store_text = engine.vm_store_text();
            std::fs::write(frame_dir.join(format!("store_{frame:05}.tsv")), &store_text)
                .expect("write frame store text");
        }
        let store_text = engine.vm_store_text();
        let digest = yu_model::sysvar_abi::sha256_hex(store_text.as_bytes());
        let mut extra = String::from("[");
        if let Some(tlist) = engine.vm_task_debug_json() {
            extra = tlist;
        } else {
            extra.push(']');
        }
        let (trace_count, chain_hex) = engine.vm_compact_trace_summary();
        let cmd_count = engine
            .command_hits()
            .map_or(trace_count, |hits| hits.iter().sum::<u64>());
        frames_meta.push(format!(
            "{{\"frame\":{frame},\"commands\":{cmd_count},\"chain_sha256\":\"{chain_hex}\",\"slots\":{},\"store_fingerprint\":\"{}\",\"store_sha256\":\"{digest}\",\"tasks\":{tj},\"task_details\":{extra}}}",
            store_text.lines().count(),
            excluded_store_fingerprint(&store_text, &excluded),
        ));
        if std::env::var_os("EUPHORIA_VM_EXACT_STOP").is_some()
            && let Some(limit) = std::env::var("EUPHORIA_VM_COMMAND_LIMIT")
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
            && cmd_count >= limit
        {
            std::fs::write(frame_dir.join("store_final.tsv"), &store_text).expect("write final store text");
            stopped_by_limit = true;
            break;
        }
    }
    if !stopped_by_limit
        && let Ok(last_text) =
            std::fs::read_to_string(frame_dir.join(format!("store_{:05}.tsv", frames.saturating_sub(1))))
    {
        std::fs::write(frame_dir.join("store_final.tsv"), last_text).expect("write final store text");
    }
    let (count, chain) = engine.vm_compact_trace_summary();
    engine.set_vm_compact_trace(None, &[]);
    let out_json = format!(
        "{{\"commands\":{count},\"chain_sha256\":\"{chain}\",\"frames\":[{}]}}\n",
        frames_meta.join(",")
    );
    let summary_path = std::env::var_os("EUPHORIA_VM_SUMMARY")
        .map_or_else(|| opts.out.join("vm_summary.json"), std::path::PathBuf::from);
    let mut file = std::fs::File::create(summary_path).expect("create vm summary");
    file.write_all(out_json.as_bytes()).expect("write vm summary");
}

fn excluded_store_fingerprint(store_text: &str, excluded: &[u16]) -> String {
    let mut fp = [0u8; 32];
    for line in store_text.lines().filter(|l| !l.is_empty()) {
        let id: u16 = line
            .split('\t')
            .next()
            .and_then(|v| v.parse().ok())
            .expect("store row variable id");
        if excluded.contains(&id) {
            continue;
        }
        let digest = yu_model::sysvar_abi::sha256_digest(line.as_bytes());
        for i in 0..32 {
            fp[i] ^= digest[i];
        }
    }
    fp.iter().map(|b| format!("{b:02x}")).collect()
}
