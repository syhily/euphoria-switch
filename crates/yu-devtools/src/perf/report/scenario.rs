use yu_format::json::Value as Json;

use super::json_num;
use super::json_obj;
use super::json_str;
use super::step::step_json;
use crate::perf::result::Audit;
use crate::perf::result::Finding;
use crate::perf::result::ScenarioResult;
use crate::perf::sample::TickSample;

fn audit_json(audit: &Audit) -> Json {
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

fn finding_json(finding: &Finding) -> Json {
    json_obj(vec![
        ("level", json_str(finding.level.as_str())),
        ("scenario", json_str(finding.scenario)),
        ("step", json_str(finding.step)),
        ("kind", json_str(finding.kind)),
        ("detail", json_str(finding.detail.clone())),
    ])
}

fn native_profile_json((step, p): &(&str, yu_vm::vm::NativeProfile)) -> Json {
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

pub fn scenario_json(result: &ScenarioResult) -> Json {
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

pub(crate) fn overall(result: &ScenarioResult) -> Overall {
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

pub(crate) struct Overall {
    pub frames: usize,
    pub p50: f64,
    pub p95: f64,
    pub p99: f64,
    pub max: f64,
}

pub(super) fn percentile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        0.0
    } else {
        sorted[((sorted.len() - 1) as f64 * q) as usize]
    }
}
