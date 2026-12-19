use super::*;

pub(super) fn json_num(value: f64) -> Json {
    Json::Number(if value.is_finite() { value } else { 0.0 })
}

pub(super) fn json_str(value: impl Into<String>) -> Json {
    Json::String(value.into())
}

pub(super) fn json_obj(pairs: Vec<(&str, Json)>) -> Json {
    Json::Object(pairs.into_iter().map(|(key, value)| (key.to_string(), value)).collect())
}

pub(super) fn render_sample_json(sample: RenderSample) -> Json {
    let p = sample.phases;
    let num = |n: u64| json_num(n as f64);
    json_obj(vec![
        ("frame", num(sample.frame)),
        ("render_ms", json_num(sample.render_ms)),
        ("plan_us", num(p.plan_us)),
        ("encode_us", num(p.encode_us)),
        ("submit_us", num(p.submit_us)),
        ("readback_us", num(p.readback_us)),
        ("tail_us", num(p.tail_us)),
        ("image_and_copy_us", num(p.image_us)),
        ("apply_copy_us", p.apply_copy_us.map(num).unwrap_or(Json::Null)),
        ("image_ops", num(p.image_ops)),
        ("copy_ops", num(p.copy_ops)),
        ("text_us", num(p.text_us)),
        ("text_cpu_readback_us", num(p.text_cpu_readback_us)),
        ("text_cpu_readbacks", num(p.text_cpu_readbacks)),
        ("decode_us", num(p.decode_us)),
        ("decode_bytes", num(p.decode_bytes)),
        ("asset_upload_us", num(p.asset_upload_us)),
        ("upload_asset_bytes", num(p.upload_asset_bytes)),
        ("uploads", num(p.uploads)),
        ("upload_bytes", num(p.upload_bytes)),
        ("readback_bytes", num(p.readback_bytes)),
        ("copy_count", num(p.copy_count)),
        ("copy_bytes", num(p.copy_bytes)),
        ("draw_calls", num(p.draw_calls)),
        ("snapshot_alloc", num(p.snapshot_alloc)),
        ("surface_passes", num(p.surface_passes)),
        ("blits", num(p.blits)),
        ("alias_hits", num(p.alias_hits)),
        ("materialized", num(p.materialized)),
        ("reused_layers", num(p.reused_layers)),
        ("cpu_fallbacks", num(p.cpu_fallbacks)),
    ])
}

pub(super) fn step_json(step: &StepResult) -> Json {
    json_obj(vec![
        ("name", json_str(step.name)),
        ("warm", Json::Bool(step.warm)),
        ("transition", Json::Bool(step.transition)),
        ("frames", json_num(f64::from(step.frames))),
        ("p50_ms", json_num(step.p50_ms)),
        ("p90_ms", json_num(step.p90_ms)),
        ("p99_ms", json_num(step.p99_ms)),
        ("max_ms", json_num(step.max_ms)),
        ("mean_ms", json_num(step.mean_ms)),
        ("wall_p99_ms", json_num(step.wall_p99_ms)),
        ("wall_max_ms", json_num(step.wall_max_ms)),
        ("commands", json_num(step.commands as f64)),
        ("max_commands", json_num(f64::from(step.max_commands))),
        ("max_ops", json_num(f64::from(step.max_ops))),
        ("max_layers", json_num(f64::from(step.max_layers))),
        ("max_active", json_num(f64::from(step.max_active))),
        ("max_visible", json_num(f64::from(step.max_visible))),
        ("max_tick_ms", json_num(step.max_tick_ms)),
        (
            "peak_tick",
            step.peak_tick
                .as_ref()
                .map(|p| {
                    json_obj(vec![
                        ("graphics_host", p.graphics_json()),
                        ("frame", json_num(p.frame as f64)),
                        ("commands", json_num(p.commands as f64)),
                        ("tick_ms", json_num(p.tick_ms)),
                        ("pump_ms", json_num(p.pump_ms)),
                        ("outside_pump_ms", json_num(p.outside_pump_ms)),
                        ("tick_preload_ms", json_num(p.tick_preload_ms)),
                        ("build_ms", json_num(p.build_ms)),
                        ("sweep_ms", json_num(p.sweep_ms)),
                        ("render_ms", json_num(p.render_ms)),
                    ])
                })
                .unwrap_or(Json::Null),
        ),
        ("max_vm_ms", json_num(step.max_vm_ms)),
        ("mean_vm_ms", json_num(step.mean_vm_ms)),
        ("max_build_ms", json_num(step.max_build_ms)),
        ("mean_build_ms", json_num(step.mean_build_ms)),
        ("max_render_ms", json_num(step.max_render_ms)),
        ("mean_render_ms", json_num(step.mean_render_ms)),
        ("rendered_frames", json_num(f64::from(step.rendered_frames))),
        (
            "peak_render",
            step.peak_render.map(render_sample_json).unwrap_or(Json::Null),
        ),
        (
            "peak_submit",
            step.peak_submit.map(render_sample_json).unwrap_or(Json::Null),
        ),
        (
            "mean_render_phases_ms",
            Json::Array(step.mean_phase_ms.iter().map(|v| json_num(*v)).collect()),
        ),
        ("max_preload_ms", json_num(step.max_preload_ms)),
        ("mean_preload_ms", json_num(step.mean_preload_ms)),
        ("max_sound_decode_ms", json_num(step.max_sound_decode_ms)),
        ("underruns", json_num(step.underruns as f64)),
        ("slow_seeks", json_num(step.slow_seeks as f64)),
        ("glyph_misses", json_num(step.glyph_misses as f64)),
        ("glyph_insertions", json_num(step.glyph_insertions as f64)),
        ("glyph_evictions", json_num(step.glyph_evictions as f64)),
        ("glyph_entries", json_num(step.glyph_entries as f64)),
        ("varact_ops", json_num(step.varact_ops as f64)),
        ("varact_bytes", json_num(step.varact_bytes as f64)),
        ("drift", json_num(step.drift)),
        ("movie_frames", json_num(f64::from(step.movie_frames))),
        ("start_frame", json_num(step.start_frame as f64)),
        ("end_frame", json_num(step.end_frame as f64)),
    ])
}

pub(super) fn audit_json(audit: &Audit) -> Json {
    json_obj(vec![
        ("name", json_str(audit.name)),
        ("anchor", audit.anchor.map(json_str).unwrap_or(Json::Null)),
        ("frame", json_num(audit.frame as f64)),
        ("layers", json_num(f64::from(audit.layers))),
        ("nodes", json_num(audit.nodes as f64)),
        ("ops", json_num(f64::from(audit.ops))),
        ("active", json_num(f64::from(audit.active))),
        ("visible", json_num(f64::from(audit.visible))),
        ("tasks", json_num(audit.tasks as f64)),
        ("resident_bytes", json_num(audit.resident_bytes as f64)),
        ("evicted", json_num(audit.evicted as f64)),
        ("textures", json_num(audit.textures as f64)),
        ("image_log", json_num(audit.image_log as f64)),
        ("copy_log", json_num(audit.copy_log as f64)),
        ("position", audit.position.clone().map(json_str).unwrap_or(Json::Null)),
    ])
}

pub(super) fn finding_json(finding: &Finding) -> Json {
    json_obj(vec![
        ("level", json_str(finding.level.as_str())),
        ("scenario", json_str(finding.scenario)),
        ("step", json_str(finding.step)),
        ("kind", json_str(finding.kind)),
        ("detail", json_str(finding.detail.clone())),
    ])
}

pub(super) fn native_profile_json((step, p): &(&str, yu_vm::vm::NativeProfile)) -> Json {
    fn ranked<'a, K: Copy + Ord + 'a>(
        counts: impl Iterator<Item = (&'a K, &'a u64)>,
        fields: impl Fn(K) -> Vec<(&'static str, Json)>,
    ) -> Json {
        let mut rows: Vec<_> = counts.collect();
        rows.sort_unstable_by_key(|&(&key, &hits)| (std::cmp::Reverse(hits), key));
        Json::Array(
            rows.into_iter()
                .map(|(&key, &hits)| {
                    let mut row = fields(key);
                    row.push(("hits", json_num(hits as f64)));
                    json_obj(row)
                })
                .collect(),
        )
    }
    let site = |(script, pc)| vec![("script", json_num(script as f64)), ("pc", json_num(pc as f64))];
    let edge = |(from, (script, pc))| {
        let mut row = site(from);
        row.push(("to_script", json_num(script as f64)));
        row.push(("to_pc", json_num(pc as f64)));
        row
    };
    json_obj(vec![
        ("step", json_str(*step)),
        ("blocks", ranked(p.blocks.iter(), site)),
        ("edges", ranked(p.edges.iter(), edge)),
        (
            "lengths",
            ranked(p.lengths.iter(), |len| vec![("length", json_num(len as f64))]),
        ),
        (
            "exits",
            ranked(p.exits.iter(), |(at, reason)| {
                let mut row = site(at);
                row.push(("reason", json_str(reason)));
                row
            }),
        ),
        ("guards", ranked(p.guards.iter(), site)),
        ("partial", ranked(p.partial.iter(), edge)),
        ("capped_bursts", json_num(p.capped_bursts as f64)),
        ("slow_bursts", json_num(p.slow_bursts as f64)),
    ])
}

pub(super) fn scenario_json(result: &ScenarioResult) -> Json {
    let slow: Vec<Json> = result
        .slow_frames
        .iter()
        .chain(result.warm_frames.iter())
        .map(|frame| {
            let sample = TickSample::new(&frame.report, frame.build_ms, frame.preload_ms);
            json_obj(vec![
                ("frame", json_num(frame.report.frame as f64)),
                ("step", json_str(frame.step)),
                ("warm", Json::Bool(frame.warm)),
                ("ms", json_num(frame.report.ms)),
                ("tick_ms", json_num(frame.report.tick_ms)),
                ("render_ms", json_num(frame.report.render_ms)),
                ("wall_ms", json_num(frame.wall_ms)),
                ("commands", json_num(f64::from(frame.report.commands))),
                ("ops", json_num(f64::from(frame.report.ops))),
                ("layers", json_num(f64::from(frame.report.layers))),
                ("graphics_host", sample.graphics_json()),
                ("vm_ms", json_num(sample.vm_ms())),
                ("pump_ms", json_num(sample.pump_ms)),
                ("outside_pump_ms", json_num(sample.outside_pump_ms)),
                ("tick_preload_ms", json_num(sample.tick_preload_ms)),
                ("sweep_ms", json_num(sample.sweep_ms)),
                ("build_ms", json_num(frame.build_ms)),
                ("preload_ms", json_num(frame.preload_ms)),
                ("position", frame.position.clone().map(json_str).unwrap_or(Json::Null)),
                (
                    "image_log",
                    frame
                        .op_summary
                        .as_ref()
                        .map(|s| json_num(s.image_log_len as f64))
                        .unwrap_or(Json::Null),
                ),
                (
                    "copy_log",
                    frame
                        .op_summary
                        .as_ref()
                        .map(|s| json_num(s.copy_log_len as f64))
                        .unwrap_or(Json::Null),
                ),
            ])
        })
        .collect();
    let profiles: Vec<Json> = result
        .profiles
        .iter()
        .map(|profile| {
            let rows: Vec<Json> = profile
                .rows
                .iter()
                .map(|(name, hits, ns)| {
                    json_obj(vec![
                        ("command", json_str(name.clone())),
                        ("hits", json_num(*hits as f64)),
                        ("ns", json_num(*ns as f64)),
                        ("ms", json_num(*ns as f64 / 1e6)),
                    ])
                })
                .collect();
            let sites: Vec<Json> = profile
                .sites
                .iter()
                .map(|(command, script, pc, hits)| {
                    json_obj(vec![
                        ("command", json_str(command.clone())),
                        ("script", json_num(f64::from(*script))),
                        ("pc", json_num(f64::from(*pc))),
                        ("hits", json_num(*hits as f64)),
                    ])
                })
                .collect();
            json_obj(vec![
                ("step", json_str(profile.step)),
                ("total_ms", json_num(profile.total_ns as f64 / 1e6)),
                ("rows", Json::Array(rows)),
                ("sites", Json::Array(sites)),
            ])
        })
        .collect();
    let diags: Vec<Json> = result
        .diags
        .iter()
        .map(|(key, diag)| {
            json_obj(vec![
                ("key", json_str(key.clone())),
                ("severity", json_str(diag.severity.clone())),
                ("count", json_num(diag.count as f64)),
                ("sample", json_str(diag.sample.clone())),
            ])
        })
        .collect();
    let overall = overall(result);
    json_obj(vec![
        ("name", json_str(result.name)),
        ("wall_s", json_num(result.wall_s)),
        ("logical_commands", json_num(result.aot.logical_commands() as f64)),
        (
            "scheduled_commands",
            json_num(result.steps.iter().map(|s| s.commands).sum::<u64>() as f64),
        ),
        (
            "opcode_hits",
            Json::Array(result.opcode_hits.iter().map(|&n| json_num(n as f64)).collect()),
        ),
        ("aot_commands", json_num(result.aot.native as f64)),
        ("aot_blocks", json_num(result.aot.native_blocks as f64)),
        ("aot_chains", json_num(result.aot.native_chains as f64)),
        ("aot_indirect", json_num(result.aot.native_indirect as f64)),
        ("aot_direct", json_num(result.aot.native_direct as f64)),
        ("aot_guards", json_num(result.aot.native_guards as f64)),
        ("archived_commands", json_num(result.aot.archived as f64)),
        ("runtime_commands", json_num(result.aot.runtime as f64)),
        ("generic_commands", json_num(result.aot.generic as f64)),
        ("unbound_commands", json_num(result.aot.unbound as f64)),
        ("archived_scripts", json_num(result.aot.loaded_scripts as f64)),
        ("lowered_scripts", json_num(result.aot.lowered_scripts as f64)),
        (
            "path_intern",
            json_obj(vec![
                ("hits", json_num(result.path_intern.0 as f64)),
                ("misses", json_num(result.path_intern.1 as f64)),
                ("entries", json_num(result.path_intern.2 as f64)),
            ]),
        ),
        (
            "overall",
            json_obj(vec![
                ("frames", json_num(overall.frames as f64)),
                ("p50_ms", json_num(overall.p50)),
                ("p95_ms", json_num(overall.p95)),
                ("p99_ms", json_num(overall.p99)),
                ("max_ms", json_num(overall.max)),
            ]),
        ),
        ("steps", Json::Array(result.steps.iter().map(step_json).collect())),
        ("audits", Json::Array(result.audits.iter().map(audit_json).collect())),
        ("slow_frames", Json::Array(slow)),
        ("vm_profiles", Json::Array(profiles)),
        (
            "native_profiles",
            Json::Array(result.native_profiles.iter().map(native_profile_json).collect()),
        ),
        ("diags", Json::Array(diags)),
        (
            "findings",
            Json::Array(result.findings.iter().map(finding_json).collect()),
        ),
    ])
}

pub(super) fn build_report(results: &[ScenarioResult], opts: &Options) -> Json {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut counts = [0u64; 3];
    for result in results {
        for finding in &result.findings {
            counts[finding.level as usize] += 1;
        }
    }
    json_obj(vec![
        ("root", json_str(opts.root.display().to_string())),
        ("tool", json_str("euphoria-perf")),
        ("timestamp_unix", json_num(timestamp as f64)),
        ("unfused", Json::Bool(opts.unfused)),
        ("native_profile", Json::Bool(opts.native_profile)),
        ("graphics_profile", Json::Bool(opts.graphics_profile)),
        ("gpu", Json::Bool(opts.gpu)),
        (
            "pump_cap",
            opts.pump_cap.map(|cap| json_num(cap as f64)).unwrap_or(Json::Null),
        ),
        (
            "script_clock",
            json_str(format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
                opts.clock.year,
                opts.clock.month,
                opts.clock.day,
                opts.clock.hour,
                opts.clock.minute,
                opts.clock.second
            )),
        ),
        (
            "summary",
            json_obj(vec![
                ("info", json_num(counts[0] as f64)),
                ("warn", json_num(counts[1] as f64)),
                ("critical", json_num(counts[2] as f64)),
            ]),
        ),
        ("scenarios", Json::Array(results.iter().map(scenario_json).collect())),
    ])
}
