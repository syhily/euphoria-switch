use std::fs;
use std::path::Path;
use std::time::Duration;

use crate::metrics::Sample;
use crate::residency::cpu_pixels_slope_verdict;
use crate::residency::hot_set_md;
use crate::residency::l0_verdict;
use crate::scenarios::RecyclePoint;
use crate::scenarios::ScenarioStats;
use crate::stats;

const MIB: f64 = 1_048_576.0;
const MIN_SLOPE_WINDOWS: usize = 4;
const MIN_SLOPE_SPAN_S: f64 = 30.0;
const STEADY_FRACTION: f64 = 0.75;
const WHOLE_RUN_FRACTION: f64 = 2.0 / 3.0;
const SLOPE_WINDOW: usize = 8;

// Sink pool entries, glyph atlas pages, target sets and the swapchain textures are not
// counted individually by the renderer ledgers.
pub(crate) const HAL_TEXTURE_LEDGER_SLACK: u64 = 256;

#[derive(Clone, Debug)]
pub(crate) struct Thresholds {
    pub(crate) gpu_mib_per_min: f64,

    pub(crate) footprint_mib_per_min: f64,

    pub(crate) recycle_ratio: f64,

    pub(crate) latency_ratio: f64,

    pub(crate) compare_ratio: f64,

    pub(crate) fd_growth: u64,

    pub(crate) thread_growth: u64,

    pub(crate) warmup: Duration,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            gpu_mib_per_min: 1.0,
            footprint_mib_per_min: 1.0,
            recycle_ratio: 1.10,
            latency_ratio: 1.20,
            compare_ratio: 1.15,
            fd_growth: 32,
            thread_growth: 2,
            warmup: Duration::from_secs(60),
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct RunInfo {
    pub(crate) tier: String,

    pub(crate) adapter: String,

    pub(crate) data_dir: String,

    pub(crate) pacing: String,

    pub(crate) present: bool,

    pub(crate) budgets: String,

    pub(crate) sample_every: Duration,

    pub(crate) total: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    Pass,

    Fail,

    Inconclusive,
}

impl Status {
    fn label(self) -> &'static str {
        match self {
            Self::Pass => "PASS",
            Self::Fail => "FAIL",
            Self::Inconclusive => "n/a",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Verdict {
    pub(crate) criterion: String,

    pub(crate) status: Status,

    pub(crate) detail: String,
}

#[derive(Clone, Debug)]
pub(crate) struct ScenarioRow {
    pub(crate) name: String,

    pub(crate) iters: u32,

    pub(crate) lines: u64,

    pub(crate) frames: u64,

    pub(crate) seconds: f64,

    pub(crate) fps: f64,

    pub(crate) samples: usize,

    pub(crate) frame_p95_first_ms: f64,

    pub(crate) frame_p95_second_ms: f64,

    pub(crate) line_p95_first_ms: f64,

    pub(crate) line_p95_second_ms: f64,

    pub(crate) metal_start_mib: f64,

    pub(crate) metal_end_mib: f64,

    pub(crate) metal_peak_mib: f64,

    pub(crate) metal_slope_mib_min: Option<f64>,

    pub(crate) footprint_start_mib: f64,

    pub(crate) footprint_end_mib: f64,

    pub(crate) footprint_peak_mib: f64,

    pub(crate) footprint_slope_mib_min: Option<f64>,

    pub(crate) footprint_ex_assets_slope_mib_min: Option<f64>,

    pub(crate) live_slope_mib_min: Option<f64>,

    pub(crate) gpu_start_mib: f64,

    pub(crate) gpu_end_mib: f64,

    pub(crate) gpu_peak_mib: f64,

    pub(crate) gpu_slope_mib_min: Option<f64>,

    pub(crate) unaccounted_slope_mib_min: Option<f64>,

    pub(crate) note: Option<String>,
}

fn scenario_samples<'a>(rows: &'a [Sample], name: &str) -> Vec<&'a Sample> {
    rows.iter().filter(|row| row.scenario == name).collect()
}

fn warmup_cut(scenario_rows: &[&Sample], warmup: Duration) -> f64 {
    let first = scenario_rows.first().map_or(0.0, |row| row.elapsed_s);
    let last = scenario_rows.last().map_or(0.0, |row| row.elapsed_s);
    first + warmup.as_secs_f64().min((last - first).max(0.0) * 0.25)
}

fn window_minima(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    points
        .chunks_exact(SLOPE_WINDOW)
        .map(|window| {
            let min = window.iter().map(|(_, value)| *value).fold(f64::INFINITY, f64::min);
            (window[0].0, min)
        })
        .collect()
}

fn fit_slope(minima: &[(f64, f64)]) -> Option<f64> {
    if minima.len() < MIN_SLOPE_WINDOWS || minima[minima.len() - 1].0 - minima[0].0 < MIN_SLOPE_SPAN_S {
        return None;
    }
    stats::linear_slope(minima).map(stats::bytes_per_second_to_mib_per_minute)
}

fn is_cyclic(scenario_rows: &[&Sample]) -> bool {
    scenario_rows.iter().any(|row| row.iter != scenario_rows[0].iter)
}

fn slope_after(scenario_rows: &[&Sample], warmup: Duration, value: impl Fn(&Sample) -> f64) -> Option<f64> {
    if is_cyclic(scenario_rows) {
        let cut = last_iteration_cut(scenario_rows);
        let points: Vec<(f64, f64)> = scenario_rows
            .iter()
            .filter(|row| row.elapsed_s >= cut)
            .map(|row| (row.elapsed_s, value(row)))
            .collect();
        return fit_slope(&window_minima(&points));
    }
    let cut = steady_cut(scenario_rows, warmup);
    let points: Vec<(f64, f64)> = scenario_rows
        .iter()
        .filter(|row| row.elapsed_s >= cut)
        .map(|row| (row.elapsed_s, value(row)))
        .collect();
    fit_slope(&window_minima(&points))
}

fn last_iteration_cut(scenario_rows: &[&Sample]) -> f64 {
    let last = scenario_rows.last().map_or(0.0, |row| row.elapsed_s);
    let iter = scenario_rows.last().map_or(0, |row| row.iter);
    let start = scenario_rows
        .iter()
        .rev()
        .take_while(|row| row.iter == iter)
        .last()
        .map_or(last, |row| row.elapsed_s);
    start + (last - start) / 2.0
}

fn steady_cut(scenario_rows: &[&Sample], warmup: Duration) -> f64 {
    let first = scenario_rows.first().map_or(0.0, |row| row.elapsed_s);
    let last = scenario_rows.last().map_or(0.0, |row| row.elapsed_s);
    warmup_cut(scenario_rows, warmup).max(first + (last - first) * STEADY_FRACTION)
}

fn whole_run_cut(rows: &[Sample], warmup: Duration) -> f64 {
    let first = rows.first().map_or(0.0, |row| row.elapsed_s);
    let last = rows.last().map_or(0.0, |row| row.elapsed_s);
    let warmup_end = rows
        .iter()
        .rfind(|row| row.scenario == "warmup")
        .map_or(first, |row| row.elapsed_s);
    (warmup_end + warmup.as_secs_f64())
        .min(first + (last - first) * 0.4)
        .max(first + (last - first) * WHOLE_RUN_FRACTION)
}

pub(crate) fn slope_since_public(rows: &[Sample], cut: f64, value: impl Fn(&Sample) -> f64) -> Option<f64> {
    slope_since(rows, cut, value)
}

fn slope_since(rows: &[Sample], cut: f64, value: impl Fn(&Sample) -> f64) -> Option<f64> {
    let points: Vec<(f64, f64)> = rows
        .iter()
        .filter(|row| row.elapsed_s >= cut)
        .map(|row| (row.elapsed_s, value(row)))
        .collect();
    fit_slope(&window_minima(&points))
}

fn scenario_groups(rows: &[Sample], cut: f64) -> Vec<(&str, Vec<&Sample>)> {
    let mut groups: Vec<(&str, Vec<&Sample>)> = Vec::new();
    for row in rows.iter().filter(|row| row.elapsed_s >= cut) {
        match groups.last_mut() {
            Some((name, group)) if *name == row.scenario.as_str() => group.push(row),
            _ => groups.push((row.scenario.as_str(), vec![row])),
        }
    }
    groups
}

fn grouped_slopes(rows: &[Sample], cut: f64, value: impl Fn(&Sample) -> f64 + Copy) -> Vec<(String, Option<f64>)> {
    scenario_groups(rows, cut)
        .into_iter()
        .map(|(name, group)| (name.to_string(), slope_after(&group, Duration::from_secs(0), value)))
        .collect()
}

fn grouped_verdict(
    criterion: &str,
    slopes: &[(String, Option<f64>)],
    limit: f64,
    note: impl Fn() -> String,
) -> Verdict {
    let worst = slopes
        .iter()
        .filter_map(|(_, slope)| *slope)
        .fold(f64::NEG_INFINITY, f64::max);
    let listing = slopes
        .iter()
        .map(|(name, slope)| {
            format!(
                "{name} {}",
                slope.map_or_else(|| "n/a".to_string(), |slope| format!("{slope:+.2}"))
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    Verdict {
        criterion: criterion.to_string(),
        status: if slopes.iter().all(|(_, slope)| slope.is_none()) {
            Status::Inconclusive
        } else if worst <= limit {
            Status::Pass
        } else {
            Status::Fail
        },
        detail: format!(
            "per-scenario slopes (MiB/min) after the steady cut: {listing}; worst {worst:+.2} (limit {limit:.1}); {}",
            note()
        ),
    }
}

fn steady_verdict(
    criterion: &str,
    metal: Option<f64>,
    gpu: Option<f64>,
    unaccounted: Option<f64>,
    limit: f64,
) -> Verdict {
    Verdict {
        criterion: criterion.to_string(),
        status: match (metal, gpu, unaccounted) {
            (Some(metal), Some(gpu), Some(unaccounted)) if metal <= limit && gpu <= limit && unaccounted <= limit => {
                Status::Pass
            }
            (Some(_), Some(_), Some(_)) => Status::Fail,
            _ => Status::Inconclusive,
        },
        detail: match (metal, gpu, unaccounted) {
            (Some(metal), Some(gpu), Some(unaccounted)) => {
                format!(
                    "metal {metal:+.2}, renderer total {gpu:+.2}, unaccounted {unaccounted:+.2} MiB/min beyond the budgeted pools (limit {limit:.1})"
                )
            }
            _ => format!(
                "fewer than {MIN_SLOPE_WINDOWS} {SLOPE_WINDOW}s windows or {MIN_SLOPE_SPAN_S:.0}s after warm-up"
            ),
        },
    }
}

fn halves(scenario_rows: &[&Sample], value: impl Fn(&Sample) -> f64) -> (Vec<f64>, Vec<f64>) {
    let first = scenario_rows.first().map_or(0.0, |row| row.elapsed_s);
    let last = scenario_rows.last().map_or(0.0, |row| row.elapsed_s);
    let mid = (first + last) / 2.0;
    scenario_rows
        .iter()
        .fold((Vec::new(), Vec::new()), |(mut a, mut b), row| {
            if row.elapsed_s < mid {
                a.push(value(row));
            } else {
                b.push(value(row));
            }
            (a, b)
        })
}

fn split_half(values: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let mid = values.len() / 2;
    (values[..mid].to_vec(), values[mid..].to_vec())
}

fn live_beyond_caches(row: &Sample) -> f64 {
    (row.malloc_live_bytes
        .saturating_sub(row.pixel_kind_cache_bytes)
        .saturating_sub(row.pixel_kind_snapshot_bytes)
        .saturating_sub(row.cpu_glyph_sheets)
        .saturating_sub(row.cpu_fonts)
        .saturating_sub(row.cpu_movie_bytes)
        .saturating_sub(row.cpu_sound_bytes)) as f64
}

fn mib(bytes: u64) -> f64 {
    bytes as f64 / MIB
}

pub(crate) fn scenario_table(
    rows: &[Sample],
    scenarios: &[ScenarioStats],
    thresholds: &Thresholds,
) -> Vec<ScenarioRow> {
    scenarios
        .iter()
        .filter_map(|scenario| {
            let samples = scenario_samples(rows, &scenario.name);
            let (first, last) = (*samples.first()?, *samples.last()?);
            let (frame_first, frame_second) = halves(&samples, |row| row.frame_p95_ms);
            let (lat_first, lat_second) = split_half(&scenario.line_latency_ms);
            let seconds = scenario.duration.as_secs_f64();
            Some(ScenarioRow {
                name: scenario.name.clone(),
                iters: scenario.iters,
                lines: scenario.lines,
                frames: scenario.frames,
                seconds,
                fps: if seconds > 0.0 {
                    scenario.frames as f64 / seconds
                } else {
                    0.0
                },
                samples: samples.len(),
                frame_p95_first_ms: stats::percentile(&frame_first, 95.0),
                frame_p95_second_ms: stats::percentile(&frame_second, 95.0),
                line_p95_first_ms: stats::percentile(&lat_first, 95.0),
                line_p95_second_ms: stats::percentile(&lat_second, 95.0),
                metal_start_mib: mib(first.metal_bytes),
                metal_end_mib: mib(last.metal_bytes),
                metal_peak_mib: samples.iter().map(|row| row.metal_bytes).max().map_or(0.0, mib),
                metal_slope_mib_min: slope_after(&samples, thresholds.warmup, |row| {
                    row.metal_bytes.saturating_sub(row.gpu_cached_bytes as u64) as f64
                }),
                footprint_start_mib: mib(first.footprint_bytes),
                footprint_end_mib: mib(last.footprint_bytes),
                footprint_peak_mib: samples.iter().map(|row| row.footprint_bytes).max().map_or(0.0, mib),
                footprint_slope_mib_min: slope_after(&samples, thresholds.warmup, |row| row.footprint_bytes as f64),
                footprint_ex_assets_slope_mib_min: slope_after(&samples, thresholds.warmup, |row| {
                    row.footprint_bytes.saturating_sub(row.texture_store_bytes as u64) as f64
                }),
                live_slope_mib_min: slope_after(&samples, thresholds.warmup, live_beyond_caches),
                gpu_start_mib: first.gpu_total as f64 / MIB,
                gpu_end_mib: last.gpu_total as f64 / MIB,
                gpu_peak_mib: samples.iter().map(|row| row.gpu_total).max().unwrap_or(0) as f64 / MIB,
                gpu_slope_mib_min: slope_after(&samples, thresholds.warmup, |row| {
                    row.gpu_total.saturating_sub(row.gpu_cached_bytes) as f64
                }),
                unaccounted_slope_mib_min: None,
                note: scenario.note.clone(),
            })
        })
        .map(|mut row| {
            row.unaccounted_slope_mib_min = row
                .metal_slope_mib_min
                .zip(row.gpu_slope_mib_min)
                .map(|(metal, gpu)| metal - gpu);
            row
        })
        .collect()
}

fn settled_verdict(name: &str, criterion: &str, points: &[RecyclePoint], thresholds: &Thresholds) -> Verdict {
    if points.len() < 2 {
        return Verdict {
            criterion: criterion.to_string(),
            status: Status::Inconclusive,
            detail: format!("{name}: {} checkpoint(s) recorded; need at least 2", points.len()),
        };
    }
    let base = points[0];
    let ratio = thresholds.recycle_ratio;
    let worst = |value: fn(&RecyclePoint) -> u64| points[1..].iter().map(value).max().unwrap_or(0);
    let fixed = |point: &RecyclePoint| {
        (
            point.metal_bytes.saturating_sub(point.gpu_cached_bytes as u64),
            point.gpu_total.saturating_sub(point.gpu_cached_bytes),
        )
    };
    let (base_metal, base_gpu) = fixed(&base);
    let ok = points[1..].iter().all(|point| {
        let (metal, gpu) = fixed(point);
        metal as f64 <= base_metal as f64 * ratio
            && point.footprint_bytes as f64 <= base.footprint_bytes as f64 * ratio
            && gpu as f64 <= base_gpu as f64 * ratio
    });
    Verdict {
        criterion: criterion.to_string(),
        status: if ok { Status::Pass } else { Status::Fail },
        detail: format!(
            "{name}: {} checkpoints; after the first metal={:.1} footprint={:.1} gpu={:.1} MiB; worst later metal={:.1} footprint={:.1} gpu={:.1} MiB (limit {:.0}%)",
            points.len(),
            mib(base_metal),
            mib(base.footprint_bytes),
            base_gpu as f64 / MIB,
            mib(worst(|point| point
                .metal_bytes
                .saturating_sub(point.gpu_cached_bytes as u64))),
            mib(worst(|point| point.footprint_bytes)),
            worst(|point| point.gpu_total.saturating_sub(point.gpu_cached_bytes) as u64) as f64 / MIB,
            ratio * 100.0
        ),
    }
}

fn recycling_verdicts(scenarios: &[ScenarioStats], thresholds: &Thresholds) -> Vec<Verdict> {
    scenarios
        .iter()
        .filter(|scenario| !scenario.recycle_points.is_empty())
        .map(|scenario| {
            let criterion = if scenario.name == "title" {
                "return to title recycles resources".to_string()
            } else {
                format!("settled resources per iteration ({})", scenario.name)
            };
            settled_verdict(&scenario.name, &criterion, &scenario.recycle_points, thresholds)
        })
        .collect()
}

fn entry_verdict(rows: &[Sample], scenario: &str) -> Verdict {
    let samples = scenario_samples(rows, scenario);
    let seen = |base: &str, overlays: &str| {
        samples.iter().any(|row| {
            row.base_screen == base
                && (overlays.is_empty() && row.overlay_screen.is_empty()
                    || overlays.split('|').any(|overlay| row.overlay_screen == overlay))
        })
    };
    let expected = crate::scenarios::expected_screens(scenario);
    let missing: Vec<String> = expected
        .iter()
        .filter(|(base, overlays)| !seen(base, overlays))
        .map(|(base, overlays)| format!("{base}/{overlays}"))
        .collect();
    Verdict {
        criterion: format!("entered the {scenario} scenario"),
        status: if missing.is_empty() { Status::Pass } else { Status::Fail },
        detail: if missing.is_empty() {
            format!("{} sample(s) show the expected screens", samples.len())
        } else {
            format!("never reached {}", missing.join(", "))
        },
    }
}

fn counter_verdict(rows: &[Sample], criterion: &str, value: impl Fn(&Sample) -> u64) -> Verdict {
    let delta = rows
        .last()
        .zip(rows.first())
        .map_or(0, |(last, first)| value(last).saturating_sub(value(first)));
    Verdict {
        criterion: criterion.to_string(),
        status: if delta == 0 { Status::Pass } else { Status::Fail },
        detail: format!("{delta} during the run"),
    }
}

fn ceiling_verdict(rows: &[Sample], criterion: &str, value: impl Fn(&Sample) -> u64, limit: u64) -> Verdict {
    let peak = rows.iter().map(value).max().unwrap_or(0);
    Verdict {
        criterion: criterion.to_string(),
        status: if peak <= limit { Status::Pass } else { Status::Fail },
        detail: format!("peak {peak}, limit {limit}"),
    }
}

fn growth_verdict(rows: &[Sample], criterion: &str, value: impl Fn(&Sample) -> u64 + Copy, limit: u64) -> Verdict {
    let baseline_count = (rows.len() / 10).clamp(3, 10).min(rows.len());
    let baseline: Vec<f64> = rows[..baseline_count].iter().map(|row| value(row) as f64).collect();
    let base = stats::median(&baseline);
    let final_value = rows.last().map_or(0, value) as f64;
    let peak = rows.iter().map(value).max().unwrap_or(0);
    Verdict {
        criterion: criterion.to_string(),
        status: if final_value <= base + limit as f64 {
            Status::Pass
        } else {
            Status::Fail
        },
        detail: format!("baseline {base:.0} final {final_value:.0} peak {peak} (limit +{limit})"),
    }
}

pub(crate) fn verdicts(
    rows: &[Sample],
    table: &[ScenarioRow],
    scenarios: &[ScenarioStats],
    failures: &[String],
    thresholds: &Thresholds,
) -> Vec<Verdict> {
    let mut verdicts = Vec::new();
    for row in table.iter().filter(|row| row.name != "warmup") {
        verdicts.push(entry_verdict(rows, &row.name));
        verdicts.push(steady_verdict(
            &format!("gpu memory steady state ({})", row.name),
            row.metal_slope_mib_min,
            row.gpu_slope_mib_min,
            row.unaccounted_slope_mib_min,
            thresholds.gpu_mib_per_min,
        ));
        verdicts.push(Verdict {
            criterion: format!("process live memory steady state ({})", row.name),
            status: match row.live_slope_mib_min {
                Some(slope) if slope <= thresholds.footprint_mib_per_min => Status::Pass,
                Some(_) => Status::Fail,
                None => Status::Inconclusive,
            },
            detail: match row.live_slope_mib_min {
                Some(slope) => format!(
                    "live malloc bytes beyond the decoded pixel caches and snapshots, glyph sheets, fonts, movie and sound caches {slope:+.2} MiB/min (limit {:.1}); \
                     footprint minus the asset cache {:+.2}, raw footprint {:+.2} MiB/min; footprint start {:.1} end {:.1} peak {:.1} MiB",
                    thresholds.footprint_mib_per_min,
                    row.footprint_ex_assets_slope_mib_min.unwrap_or(0.0),
                    row.footprint_slope_mib_min.unwrap_or(0.0),
                    row.footprint_start_mib,
                    row.footprint_end_mib,
                    row.footprint_peak_mib
                ),
                None => format!(
                    "fewer than {MIN_SLOPE_WINDOWS} {SLOPE_WINDOW}s windows or {MIN_SLOPE_SPAN_S:.0}s after warm-up"
                ),
            },
        });
    }
    let cut = whole_run_cut(rows, thresholds.warmup);
    let whole_metal = slope_since(rows, cut, |row| {
        row.metal_bytes.saturating_sub(row.gpu_cached_bytes as u64) as f64
    });
    let whole_gpu = slope_since(rows, cut, |row| {
        row.gpu_total.saturating_sub(row.gpu_cached_bytes) as f64
    });
    verdicts.push(steady_verdict(
        "gpu memory steady state (whole run after warm-up)",
        whole_metal,
        whole_gpu,
        whole_metal.zip(whole_gpu).map(|(metal, gpu)| metal - gpu),
        thresholds.gpu_mib_per_min,
    ));
    verdicts.push(grouped_verdict(
        "process live memory steady state (per scenario after the steady cut)",
        &grouped_slopes(rows, cut, live_beyond_caches),
        thresholds.footprint_mib_per_min,
        || {
            format!(
                "live malloc bytes beyond the decoded pixel caches and snapshots, glyph sheets, fonts, movie and sound caches, whole run from {cut:.0}s on; raw footprint {} MiB/min",
                slope_since(rows, cut, |row| row.footprint_bytes as f64)
                    .map_or_else(|| "n/a".to_string(), |slope| format!("{slope:+.2}"))
            )
        },
    ));
    verdicts.push(match table.iter().find(|row| row.name == "dialogue") {
        Some(row) if row.frame_p95_first_ms > 0.0 && row.line_p95_first_ms > 0.0 => {
            let frame_ok = row.frame_p95_second_ms <= row.frame_p95_first_ms * thresholds.latency_ratio;
            let line_ok = row.line_p95_second_ms <= row.line_p95_first_ms * thresholds.latency_ratio;
            Verdict {
                criterion: "dialogue latency second half".to_string(),
                status: if frame_ok && line_ok {
                    Status::Pass
                } else {
                    Status::Fail
                },
                detail: format!(
                    "frame p95 {:.2} -> {:.2} ms; line latency p95 {:.0} -> {:.0} ms (limit +{:.0}%)",
                    row.frame_p95_first_ms,
                    row.frame_p95_second_ms,
                    row.line_p95_first_ms,
                    row.line_p95_second_ms,
                    (thresholds.latency_ratio - 1.0) * 100.0
                ),
            }
        }
        Some(row) => Verdict {
            criterion: "dialogue latency second half".to_string(),
            status: Status::Inconclusive,
            detail: format!(
                "frame p95 {:.2} -> {:.2} ms; too few line latencies to compare",
                row.frame_p95_first_ms, row.frame_p95_second_ms
            ),
        },
        None => Verdict {
            criterion: "dialogue latency second half".to_string(),
            status: Status::Inconclusive,
            detail: "dialogue scenario not run".to_string(),
        },
    });
    verdicts.extend(recycling_verdicts(scenarios, thresholds));
    if rows.len() < 2 {
        verdicts.push(Verdict {
            criterion: "samples collected".to_string(),
            status: Status::Fail,
            detail: format!("only {} sample(s) recorded", rows.len()),
        });
        return verdicts;
    }
    verdicts.push(counter_verdict(rows, "gpu validation errors", |row| {
        row.wgpu_errors as u64
    }));
    verdicts.push(counter_verdict(rows, "gpu readback failures", |row| {
        row.sink_readback_failures
    }));
    verdicts.push(ceiling_verdict(
        rows,
        "bind groups pinning retired textures",
        |row| row.pinned_groups as u64,
        0,
    ));
    let sink_budget = rows.first().map_or(0, |row| row.sink_budget) as u64;
    verdicts.push(ceiling_verdict(
        rows,
        "sink resident bytes within the surface budget",
        |row| row.sink_resident as u64,
        sink_budget,
    ));
    verdicts.push(l0_verdict(rows));
    verdicts.push(cpu_pixels_slope_verdict(rows, cut, thresholds.footprint_mib_per_min));
    verdicts.push(growth_verdict(
        rows,
        "live hal textures beyond the renderer ledger",
        |row| {
            row.hal_textures
                .saturating_sub(row.registry_textures + row.parked_textures + row.idle_pool) as u64
        },
        HAL_TEXTURE_LEDGER_SLACK,
    ));
    verdicts.push(counter_verdict(rows, "present failures", |row| row.present_errors));
    verdicts.push(counter_verdict(rows, "script errors", |row| row.script_errors));
    verdicts.push(growth_verdict(
        rows,
        "open file descriptors",
        |row| row.fds,
        thresholds.fd_growth,
    ));
    verdicts.push(growth_verdict(
        rows,
        "thread count",
        |row| row.threads,
        thresholds.thread_growth,
    ));
    verdicts.push(Verdict {
        criterion: "no crash, deadlock or scenario abort".to_string(),
        status: if failures.is_empty() {
            Status::Pass
        } else {
            Status::Fail
        },
        detail: if failures.is_empty() {
            "all scenarios completed".to_string()
        } else {
            format!("{} failure(s); first: {}", failures.len(), failures[0])
        },
    });
    verdicts
}

pub(crate) struct ReportContext<'a> {
    pub(crate) thresholds: &'a Thresholds,

    pub(crate) failures: &'a [String],

    pub(crate) scenarios: &'a [ScenarioStats],
}

pub(crate) fn write_report(
    out_dir: &Path,
    info: &RunInfo,
    context: &ReportContext,
    rows: &[Sample],
    table: &[ScenarioRow],
    verdicts: &[Verdict],
) -> Result<bool, String> {
    let (thresholds, failures, scenarios) = (context.thresholds, context.failures, context.scenarios);
    let (first, last) = (rows.first(), rows.last());
    let peak = |value: fn(&Sample) -> u64| rows.iter().map(value).max().unwrap_or(0);
    let mut md = String::from("# macOS Soak Report\n\n");
    md.push_str(&format!(
        "- tier: {} (budget {}), wall clock {:.0}s, samples {}, frames {}\n",
        info.tier,
        humantime(info.total),
        last.map_or(0.0, |row| row.elapsed_s),
        rows.len(),
        last.map_or(0, |row| row.engine_frame)
    ));
    md.push_str(&format!(
        "- adapter: {} | data: {} | pacing: {} | present: {} | budgets: {}\n",
        info.adapter, info.data_dir, info.pacing, info.present, info.budgets
    ));
    md.push_str(&format!(
        "- sampling every {} | thresholds: gpu growth <= {:.1} MiB/min, footprint growth <= {:.1} MiB/min, recycling <= {:.0}%, latency growth <= +{:.0}%, fds +{}, threads +{}\n\n",
        humantime(info.sample_every),
        thresholds.gpu_mib_per_min,
        thresholds.footprint_mib_per_min,
        thresholds.recycle_ratio * 100.0,
        (thresholds.latency_ratio - 1.0) * 100.0,
        thresholds.fd_growth,
        thresholds.thread_growth
    ));

    md.push_str("## Scenarios\n\n");
    md.push_str("| scenario | iters | lines | frames | seconds | fps | samples | frame p95 1st→2nd (ms) | line p95 1st→2nd (ms) | metal start/end/peak (MiB) | metal slope (MiB/min) | footprint start/end/peak (MiB) | footprint slope (MiB/min) | gpu total start/end/peak (MiB) | note |\n");
    md.push_str("|---|---:|---:|---:|---:|---:|---:|---|---|---|---:|---|---:|---|---|\n");
    for row in table {
        md.push_str(&format!(
            "| {} | {} | {} | {} | {:.0} | {:.0} | {} | {:.2}→{:.2} | {:.0}→{:.0} | {:.1}/{:.1}/{:.1} | {} | {:.1}/{:.1}/{:.1} | {} | {:.1}/{:.1}/{:.1} | {} |\n",
            row.name,
            row.iters,
            row.lines,
            row.frames,
            row.seconds,
            row.fps,
            row.samples,
            row.frame_p95_first_ms,
            row.frame_p95_second_ms,
            row.line_p95_first_ms,
            row.line_p95_second_ms,
            row.metal_start_mib,
            row.metal_end_mib,
            row.metal_peak_mib,
            slope(row.metal_slope_mib_min),
            row.footprint_start_mib,
            row.footprint_end_mib,
            row.footprint_peak_mib,
            slope(row.footprint_slope_mib_min),
            row.gpu_start_mib,
            row.gpu_end_mib,
            row.gpu_peak_mib,
            row.note.as_deref().unwrap_or("")
        ));
    }
    md.push('\n');

    md.push_str("## Resources (whole run)\n\n");
    md.push_str("| resource | start | end | peak |\n|---|---:|---:|---:|\n");
    if let Some(first) = first
        && let Some(last) = last
    {
        let mut rows = vec![
            resource_row(
                "startup footprint (live malloc at the first sample, MiB)",
                first.malloc_live_bytes as u64,
                first.malloc_live_bytes as u64,
                first.malloc_live_bytes as u64,
            ),
            resource_row("rss (MiB)", first.rss_bytes, last.rss_bytes, peak(|row| row.rss_bytes)),
            resource_row(
                "footprint (MiB)",
                first.footprint_bytes,
                last.footprint_bytes,
                peak(|row| row.footprint_bytes),
            ),
            resource_row(
                "metal allocated (MiB)",
                first.metal_bytes,
                last.metal_bytes,
                peak(|row| row.metal_bytes),
            ),
            resource_row(
                "renderer gpu total (MiB)",
                first.gpu_total as u64,
                last.gpu_total as u64,
                peak(|row| row.gpu_total as u64),
            ),
        ];
        for (name, start, end) in [
            ("targets", first.gpu_targets, last.gpu_targets),
            ("surfaces", first.gpu_surfaces, last.gpu_surfaces),
            ("textures", first.gpu_textures, last.gpu_textures),
            ("sink", first.gpu_sink, last.gpu_sink),
            ("readback", first.gpu_readback, last.gpu_readback),
            ("text", first.gpu_text, last.gpu_text),
            ("vertices", first.gpu_vertices, last.gpu_vertices),
        ] {
            rows.push(resource_row(
                &format!("renderer {name} (MiB)"),
                start as u64,
                end as u64,
                0,
            ));
        }
        rows.push(resource_row(
            "decoded pixels, every holder (MiB)",
            first.pixel_bytes as u64,
            last.pixel_bytes as u64,
            peak(|row| row.pixel_bytes as u64),
        ));
        rows.push(resource_row(
            "decoded pixels held as cache / snapshot (MiB)",
            first.pixel_kind_cache_bytes as u64 + first.pixel_kind_snapshot_bytes as u64,
            last.pixel_kind_cache_bytes as u64 + last.pixel_kind_snapshot_bytes as u64,
            peak(|row| row.pixel_kind_cache_bytes as u64 + row.pixel_kind_snapshot_bytes as u64),
        ));
        rows.push(resource_row(
            "decoded pixels held as live surface (MiB)",
            first.pixel_kind_live_bytes as u64,
            last.pixel_kind_live_bytes as u64,
            peak(|row| row.pixel_kind_live_bytes as u64),
        ));
        rows.push(resource_row(
            "gpu textures through GpuPixels (MiB)",
            first.gpu_pixel_bytes as u64,
            last.gpu_pixel_bytes as u64,
            peak(|row| row.gpu_pixel_bytes as u64),
        ));
        if !last.gpu_pixel_holders.is_empty() {
            rows.push(format!(
                "| gpu texture holder sites at the end | {} |\n",
                last.gpu_pixel_holders.replace(';', " · ")
            ));
        }
        if !last.pixel_holders.is_empty() {
            rows.push(format!(
                "| decoded pixel holders at the end | {} |\n",
                last.pixel_holders.replace(';', " · ")
            ));
        }
        rows.push(resource_row(
            "metal outside renderer accounting (MiB)",
            first.gpu_unaccounted as u64,
            last.gpu_unaccounted as u64,
            peak(|row| row.gpu_unaccounted as u64),
        ));
        rows.push(resource_row(
            "sink resident (MiB)",
            first.sink_resident as u64,
            last.sink_resident as u64,
            peak(|row| row.sink_resident as u64),
        ));
        rows.push(resource_row(
            "sink input (MiB)",
            first.sink_input as u64,
            last.sink_input as u64,
            peak(|row| row.sink_input as u64),
        ));
        for line in rows {
            md.push_str(&line);
        }
        for (name, start, end, peak) in [
            (
                "pipelines",
                first.pipelines,
                last.pipelines,
                peak(|row| row.pipelines as u64) as usize,
            ),
            (
                "bind groups",
                first.bind_groups,
                last.bind_groups,
                peak(|row| row.bind_groups as u64) as usize,
            ),
            (
                "gpu textures",
                first.gpu_texture_count,
                last.gpu_texture_count,
                peak(|row| row.gpu_texture_count as u64) as usize,
            ),
            (
                "snapshots",
                first.snapshots,
                last.snapshots,
                peak(|row| row.snapshots as u64) as usize,
            ),
            (
                "hal textures",
                first.hal_textures,
                last.hal_textures,
                peak(|row| row.hal_textures as u64) as usize,
            ),
            (
                "registry textures",
                first.registry_textures,
                last.registry_textures,
                peak(|row| row.registry_textures as u64) as usize,
            ),
            (
                "gpu snapshot bytes",
                first.gfx_gpu_snapshot_bytes,
                last.gfx_gpu_snapshot_bytes,
                peak(|row| row.gfx_gpu_snapshot_bytes as u64) as usize,
            ),
            (
                "threads",
                first.threads as usize,
                last.threads as usize,
                peak(|row| row.threads) as usize,
            ),
            (
                "fds",
                first.fds as usize,
                last.fds as usize,
                peak(|row| row.fds) as usize,
            ),
        ] {
            md.push_str(&format!("| {name} | {start} | {end} | {peak} |\n"));
        }
        md.push_str(&format!(
            "| sink readback p95 (us) | {} | {} | - |\n",
            first.sink_readback_p95_us, last.sink_readback_p95_us
        ));
    }
    md.push('\n');

    md.push_str(&hot_set_md(rows, scenarios));

    md.push_str("## Counters (whole run)\n\n");
    md.push_str("| counter | delta |\n|---|---:|\n");
    if let Some(first) = first
        && let Some(last) = last
    {
        let delta = |value: fn(&Sample) -> u64| value(last).saturating_sub(value(first));
        for (name, delta) in [
            ("wgpu errors", delta(|row| row.wgpu_errors as u64)),
            ("present failures", delta(|row| row.present_errors)),
            ("readback failures", delta(|row| row.sink_readback_failures)),
            ("readbacks", delta(|row| row.sink_readbacks)),
            ("sink submits", delta(|row| row.sink_submits)),
            ("sink retired", delta(|row| row.sink_retired)),
            ("pipelines created", delta(|row| row.pipelines_created)),
            ("bind groups created", delta(|row| row.bind_groups_created)),
            ("text versions deferred", delta(|row| row.sink_text_deferred)),
            ("text versions materialized", delta(|row| row.sink_text_materialized)),
            ("script errors", delta(|row| row.script_errors)),
            ("lines observed", delta(|row| row.lines)),
        ] {
            md.push_str(&format!("| {name} | {delta} |\n"));
        }
    }
    md.push('\n');

    md.push_str("## Verdicts\n\n");
    md.push_str("| criterion | status | detail |\n|---|---|---|\n");
    for verdict in verdicts {
        md.push_str(&format!(
            "| {} | {} | {} |\n",
            verdict.criterion,
            verdict.status.label(),
            verdict.detail.replace('|', "/")
        ));
    }
    md.push('\n');
    if !failures.is_empty() {
        md.push_str("## Failures\n\n");
        for failure in failures.iter().take(40) {
            md.push_str(&format!("- {}\n", failure.replace('|', "/")));
        }
    }
    let failing: Vec<&Verdict> = verdicts
        .iter()
        .filter(|verdict| verdict.status == Status::Fail)
        .collect();
    let mut summary = if failing.is_empty() {
        "PASS\n".to_string()
    } else {
        "FAIL\n".to_string()
    };
    for verdict in &failing {
        summary.push_str(&format!("FAIL {}: {}\n", verdict.criterion, verdict.detail));
    }
    fs::write(out_dir.join("report.md"), md).map_err(|error| format!("write report.md: {error}"))?;
    fs::write(out_dir.join("verdict.txt"), summary).map_err(|error| format!("write verdict.txt: {error}"))?;
    Ok(failing.is_empty())
}

fn resource_row(name: &str, start: u64, end: u64, peak: u64) -> String {
    format!("| {name} | {:.1} | {:.1} | {:.1} |\n", mib(start), mib(end), mib(peak))
}

fn slope(value: Option<f64>) -> String {
    value.map_or_else(|| "n/a".to_string(), |slope| format!("{slope:+.2}"))
}

fn humantime(duration: Duration) -> String {
    let seconds = duration.as_secs();
    if seconds >= 3600 {
        format!("{}h{:02}m", seconds / 3600, (seconds % 3600) / 60)
    } else if seconds >= 60 {
        format!("{}m{:02}s", seconds / 60, seconds % 60)
    } else {
        format!("{seconds}s")
    }
}

#[test]
fn footprint_slope_excludes_the_asset_cache() {
    const MIB: u64 = 1024 * 1024;
    let samples: Vec<Sample> = (0..120)
        .map(|index| Sample {
            elapsed_s: f64::from(index) * 5.0,
            scenario: "dialogue".into(),
            footprint_bytes: (300 + index as u64) * MIB,
            texture_store_bytes: index as usize * MIB as usize,
            ..Default::default()
        })
        .collect();
    let rows: Vec<&Sample> = samples.iter().collect();
    let warmup = Duration::from_secs(0);
    let raw = slope_after(&rows, warmup, |row| row.footprint_bytes as f64).expect("raw slope");
    let ex_assets = slope_after(&rows, warmup, |row| {
        row.footprint_bytes.saturating_sub(row.texture_store_bytes as u64) as f64
    })
    .expect("slope without the asset cache");
    assert!(raw > 10.0, "the raw footprint climbs: {raw}");
    assert!(
        ex_assets.abs() < 0.01,
        "the growth is entirely the asset cache: {ex_assets}"
    );
}

#[test]
fn grouped_slopes_do_not_count_a_floor_change_between_scenarios() {
    let mut rows: Vec<Sample> = Vec::new();
    for (scenario, floor) in [("dialogue", 200.0), ("title", 250.0)] {
        for index in 0..120 {
            rows.push(Sample {
                elapsed_s: rows.last().map_or(0.0, |row| row.elapsed_s) + 5.0,
                scenario: scenario.into(),
                malloc_live_bytes: ((floor + (index % 3) as f64) * MIB) as usize,
                ..Default::default()
            });
        }
    }
    let live = |row: &Sample| row.malloc_live_bytes as f64;
    let whole = slope_since(&rows, 0.0, live).expect("whole-run slope");
    assert!(whole > 1.0, "one fit across both floors climbs: {whole}");
    let slopes = grouped_slopes(&rows, 0.0, live);
    assert_eq!(slopes.len(), 2, "one fit per scenario");
    for (name, slope) in &slopes {
        let slope = slope.expect("enough windows per scenario");
        assert!(slope.abs() < 1e-6, "{name} is flat on its own: {slope}");
    }
    rows.truncate(120);
    for index in 0..120 {
        rows.push(Sample {
            elapsed_s: rows.last().map_or(0.0, |row| row.elapsed_s) + 5.0,
            scenario: "title".into(),
            malloc_live_bytes: ((250.0 + index as f64) * MIB) as usize,
            ..Default::default()
        });
    }
    let slopes = grouped_slopes(&rows, 0.0, live);
    assert!(slopes[0].1.unwrap().abs() < 1e-6, "the flat scenario stays flat");
    assert!(
        slopes[1].1.unwrap() > 5.0,
        "a scenario growing 1 MiB per 5 s is judged: {}",
        slopes[1].1.unwrap()
    );
}

#[test]
fn steady_slope_ignores_the_fill_after_each_cycle_and_misaligned_minima() {
    let mut rows: Vec<Sample> = (0..360)
        .map(|index| {
            let mut row = Sample {
                elapsed_s: f64::from(index),
                iter: index / 40,
                ..Default::default()
            };
            let in_cycle = index % 40;
            let fill = if in_cycle < 10 { 30 } else { 0 };
            row.metal_bytes = (200 + fill) * 1024 * 1024;
            row.gpu_total = (150 + fill) as usize * 1024 * 1024;
            row.gpu_unaccounted = (row.metal_bytes - row.gpu_total as u64) as usize;
            row
        })
        .collect();
    for (index, row) in rows.iter_mut().enumerate() {
        if index % 8 == 3 {
            row.metal_bytes = 150 * 1024 * 1024;
        }
        if index % 8 == 6 {
            row.gpu_total = 100 * 1024 * 1024;
        }
    }
    let refs: Vec<&Sample> = rows.iter().collect();
    let warmup = Duration::from_secs(0);
    let metal = slope_after(&refs, warmup, |row| row.metal_bytes as f64).expect("metal slope");
    let gpu = slope_after(&refs, warmup, |row| row.gpu_total as f64).expect("gpu slope");
    assert!(
        metal.abs() < 1e-6 && gpu.abs() < 1e-6,
        "fills after each cycle stay out: {metal} {gpu}"
    );
    assert!((metal - gpu).abs() < 1e-6, "flat series give a flat unaccounted slope");
}
