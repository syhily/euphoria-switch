use std::collections::BTreeMap;
use std::path::Path;

use crate::metrics::Sample;
use crate::report::Status;
use crate::report::Verdict;
use crate::stats::median;

type Metric = (&'static str, fn(&Sample) -> f64);

const STEADY_METRICS: [Metric; 4] = [
    ("metal_bytes", |row| row.metal_bytes as f64),
    ("footprint_bytes", |row| row.footprint_bytes as f64),
    ("rss_bytes", |row| row.rss_bytes as f64),
    ("gpu_total", |row| row.gpu_total as f64),
];

const LATENCY_METRICS: [Metric; 2] = [
    ("tick_p95_ms", |row| row.tick_p95_ms),
    ("frame_p95_ms", |row| row.frame_p95_ms),
];

pub(crate) fn read_csv(path: &Path) -> Result<Vec<Sample>, String> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("read {}: {error}", path.display()))?;
    let mut lines = text.lines();
    let header: Vec<&str> = lines
        .next()
        .ok_or_else(|| format!("{} is empty", path.display()))?
        .split(',')
        .collect();
    let mut rows = Vec::new();
    for line in lines.filter(|line| !line.trim().is_empty()) {
        let fields: Vec<&str> = line.split(',').collect();
        let mut row = Sample::default();
        for (index, value) in fields.iter().enumerate() {
            let Some(column) = header.get(index) else {
                continue;
            };
            let text = (*value).to_owned();
            match *column {
                "elapsed_s" => row.elapsed_s = text.parse().unwrap_or(0.0),
                "scenario" => row.scenario = text,
                "iter" => row.iter = text.parse().unwrap_or(0),
                "engine_frame" => row.engine_frame = text.parse().unwrap_or(0),
                "frames" => row.frames = text.parse().unwrap_or(0),
                "fps" => row.fps = text.parse().unwrap_or(0.0),
                "tick_p50_ms" => row.tick_p50_ms = text.parse().unwrap_or(0.0),
                "tick_p95_ms" => row.tick_p95_ms = text.parse().unwrap_or(0.0),
                "tick_p99_ms" => row.tick_p99_ms = text.parse().unwrap_or(0.0),
                "present_p50_ms" => row.present_p50_ms = text.parse().unwrap_or(0.0),
                "present_p95_ms" => row.present_p95_ms = text.parse().unwrap_or(0.0),
                "present_p99_ms" => row.present_p99_ms = text.parse().unwrap_or(0.0),
                "frame_p50_ms" => row.frame_p50_ms = text.parse().unwrap_or(0.0),
                "frame_p95_ms" => row.frame_p95_ms = text.parse().unwrap_or(0.0),
                "frame_p99_ms" => row.frame_p99_ms = text.parse().unwrap_or(0.0),
                "rss_bytes" => row.rss_bytes = text.parse().unwrap_or(0),
                "footprint_bytes" => row.footprint_bytes = text.parse().unwrap_or(0),
                "virtual_bytes" => row.virtual_bytes = text.parse().unwrap_or(0),
                "compressed_bytes" => row.compressed_bytes = text.parse().unwrap_or(0),
                "threads" => row.threads = text.parse().unwrap_or(0),
                "fds" => row.fds = text.parse().unwrap_or(0),
                "metal_bytes" => row.metal_bytes = text.parse().unwrap_or(0),
                "gpu_total" => row.gpu_total = text.parse().unwrap_or(0),
                "gpu_targets" => row.gpu_targets = text.parse().unwrap_or(0),
                "gpu_surfaces" => row.gpu_surfaces = text.parse().unwrap_or(0),
                "gpu_textures" => row.gpu_textures = text.parse().unwrap_or(0),
                "gpu_sink" => row.gpu_sink = text.parse().unwrap_or(0),
                "gpu_sink_textures" => row.gpu_sink_textures = text.parse().unwrap_or(0),
                "gpu_sink_targets" => row.gpu_sink_targets = text.parse().unwrap_or(0),
                "gpu_sink_exact" => row.gpu_sink_exact = text.parse().unwrap_or(0),
                "gpu_sink_inputs" => row.gpu_sink_inputs = text.parse().unwrap_or(0),
                "gpu_sink_produced" => row.gpu_sink_produced = text.parse().unwrap_or(0),
                "gpu_readback" => row.gpu_readback = text.parse().unwrap_or(0),
                "gpu_text" => row.gpu_text = text.parse().unwrap_or(0),
                "gpu_vertices" => row.gpu_vertices = text.parse().unwrap_or(0),
                "gpu_cap" => row.gpu_cap = text.parse().unwrap_or(0),
                "pipelines" => row.pipelines = text.parse().unwrap_or(0),
                "bind_groups" => row.bind_groups = text.parse().unwrap_or(0),
                "pipelines_created" => row.pipelines_created = text.parse().unwrap_or(0),
                "bind_groups_created" => row.bind_groups_created = text.parse().unwrap_or(0),
                "gpu_texture_count" => row.gpu_texture_count = text.parse().unwrap_or(0),
                "snapshots" => row.snapshots = text.parse().unwrap_or(0),
                "hal_textures" => row.hal_textures = text.parse().unwrap_or(0),
                "hal_views" => row.hal_views = text.parse().unwrap_or(0),
                "hal_buffers" => row.hal_buffers = text.parse().unwrap_or(0),
                "hal_bind_groups" => row.hal_bind_groups = text.parse().unwrap_or(0),
                "hal_encoders" => row.hal_encoders = text.parse().unwrap_or(0),
                "queue_pending" => row.queue_pending = text.parse().unwrap_or(0),
                "queue_peak_pending" => row.queue_peak_pending = text.parse().unwrap_or(0),
                "queue_max_lag_us" => row.queue_max_lag_us = text.parse().unwrap_or(0),
                "queue_waits" => row.queue_waits = text.parse().unwrap_or(0),
                "queue_wait_us" => row.queue_wait_us = text.parse().unwrap_or(0),
                "registry_textures" => row.registry_textures = text.parse().unwrap_or(0),
                "registry_bytes" => row.registry_bytes = text.parse().unwrap_or(0),
                "idle_pool" => row.idle_pool = text.parse().unwrap_or(0),
                "idle_pool_bytes" => row.idle_pool_bytes = text.parse().unwrap_or(0),
                "gpu_cached_bytes" => row.gpu_cached_bytes = text.parse().unwrap_or(0),
                "gfx_gpu_snapshot_bytes" => row.gfx_gpu_snapshot_bytes = text.parse().unwrap_or(0),
                "gfx_gpu_snapshot_versions" => row.gfx_gpu_snapshot_versions = text.parse().unwrap_or(0),
                "sink_executed" => row.sink_executed = text.parse().unwrap_or(0),
                "sink_submits" => row.sink_submits = text.parse().unwrap_or(0),
                "sink_readpoint_submits" => row.sink_readpoint_submits = text.parse().unwrap_or(0),
                "sink_readbacks" => row.sink_readbacks = text.parse().unwrap_or(0),
                "sink_readback_failures" => row.sink_readback_failures = text.parse().unwrap_or(0),
                "sink_retired" => row.sink_retired = text.parse().unwrap_or(0),
                "sink_resident" => row.sink_resident = text.parse().unwrap_or(0),
                "sink_peak_live_textures" => row.sink_peak_live_textures = text.parse().unwrap_or(0),
                "sink_held_textures" => row.sink_held_textures = text.parse().unwrap_or(0),
                "sink_held_bytes" => row.sink_held_bytes = text.parse().unwrap_or(0),
                "sink_checked_out" => row.sink_checked_out = text.parse().unwrap_or(0),
                "sink_checked_out_held" => row.sink_checked_out_held = text.parse().unwrap_or(0),
                "sink_budget" => row.sink_budget = text.parse().unwrap_or(0),
                "sink_input" => row.sink_input = text.parse().unwrap_or(0),
                "sink_readback_p50_us" => row.sink_readback_p50_us = text.parse().unwrap_or(0),
                "sink_readback_p95_us" => row.sink_readback_p95_us = text.parse().unwrap_or(0),
                "sink_readback_p99_us" => row.sink_readback_p99_us = text.parse().unwrap_or(0),
                "sink_text_deferred" => row.sink_text_deferred = text.parse().unwrap_or(0),
                "sink_text_materialized" => row.sink_text_materialized = text.parse().unwrap_or(0),
                "pinned_groups" => row.pinned_groups = text.parse().unwrap_or(0),
                "cpu_pixels_bytes" => row.cpu_pixels_bytes = text.parse().unwrap_or(0),
                "gfx_cpu_pixel_budget" => row.gfx_cpu_pixel_budget = text.parse().unwrap_or(0),
                "report_layers" => row.report_layers = text.parse().unwrap_or(0),
                "report_visible" => row.report_visible = text.parse().unwrap_or(0),
                "report_text_draws" => row.report_text_draws = text.parse().unwrap_or(0),
                "report_text_glyphs" => row.report_text_glyphs = text.parse().unwrap_or(0),
                "report_skipped" => row.report_skipped = text.parse().unwrap_or(0),
                "report_missing_assets" => row.report_missing_assets = text.parse().unwrap_or(0),
                "report_diags" => row.report_diags = text.parse().unwrap_or(0),
                "live_tasks" => row.live_tasks = text.parse().unwrap_or(0),
                "script_errors" => row.script_errors = text.parse().unwrap_or(0),
                "wgpu_errors" => row.wgpu_errors = text.parse().unwrap_or(0),
                "present_errors" => row.present_errors = text.parse().unwrap_or(0),
                "lines" => row.lines = text.parse().unwrap_or(0),
                "base_screen" => row.base_screen = text,
                "overlay_screen" => row.overlay_screen = text,
                _ => {}
            }
        }
        rows.push(row);
    }
    Ok(rows)
}

fn steady_rows<'a>(rows: &[&'a Sample]) -> Vec<&'a Sample> {
    let cut = rows.len() / 3;
    rows[cut.min(rows.len())..].to_vec()
}

pub(crate) fn compare(baseline: &[Sample], current: &[Sample], ratio: f64) -> (Vec<Verdict>, String) {
    let mut md = String::from("# Baseline comparison\n\n");
    md.push_str(&format!("- ratio limit: {ratio:.2}\n\n"));
    fn group(rows: &[Sample]) -> BTreeMap<&str, Vec<&Sample>> {
        let mut grouped: BTreeMap<&str, Vec<&Sample>> = BTreeMap::new();
        for row in rows.iter().filter(|row| row.scenario != "warmup") {
            grouped.entry(row.scenario.as_str()).or_default().push(row);
        }
        grouped
    }
    let before = group(baseline);
    let after = group(current);
    let mut verdicts = Vec::new();
    let mut comparisons: Vec<(String, String, f64, f64, f64)> = Vec::new();
    for (scenario, current_rows) in &after {
        let Some(base_rows) = before.get(scenario) else {
            continue;
        };
        let base_steady = steady_rows(base_rows);
        let current_steady = steady_rows(current_rows);
        if base_steady.is_empty() || current_steady.is_empty() {
            continue;
        }
        let mut worst = 1.0f64;
        let mut regressions = Vec::new();
        for (name, value) in STEADY_METRICS.iter().chain(LATENCY_METRICS.iter()) {
            let base = median(&base_steady.iter().map(|row| value(row)).collect::<Vec<_>>());
            let now = median(&current_steady.iter().map(|row| value(row)).collect::<Vec<_>>());
            let relative = if base > 0.0 { now / base } else { 1.0 };
            comparisons.push((scenario.to_string(), (*name).to_owned(), base, now, relative));
            worst = worst.max(relative);
            if relative > ratio {
                regressions.push(format!("{name} {relative:.2}x"));
            }
        }
        verdicts.push(Verdict {
            criterion: format!("baseline comparison ({scenario})"),
            status: if regressions.is_empty() {
                Status::Pass
            } else {
                Status::Fail
            },
            detail: if regressions.is_empty() {
                format!("worst steady-state ratio {worst:.2} (limit {ratio:.2})")
            } else {
                format!("regressed: {}", regressions.join(", "))
            },
        });
    }
    md.push_str("| scenario | metric | baseline | current | ratio |\n|---|---|---:|---:|---:|\n");
    for (scenario, name, base, now, relative) in &comparisons {
        md.push_str(&format!(
            "| {scenario} | {name} | {base:.1} | {now:.1} | {relative:.2} |\n"
        ));
    }
    (verdicts, md)
}

pub(crate) fn write_compare(out_dir: &Path, md: &str) -> Result<(), String> {
    std::fs::write(out_dir.join("compare.md"), md).map_err(|error| format!("write compare.md: {error}"))
}
