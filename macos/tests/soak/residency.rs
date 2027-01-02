use crate::metrics::Sample;
use crate::report::Status;
use crate::report::Verdict;
use crate::scenarios::ScenarioStats;
use crate::stats;

const MIB: f64 = 1_048_576.0;

const GAP_LABELS: [&str; 7] = ["<1s", "<2s", "<5s", "<10s", "<30s", "<60s", ">=60s"];

fn scenario_rows<'a>(rows: &'a [Sample], name: &str) -> Vec<&'a Sample> {
    rows.iter().filter(|row| row.scenario == name).collect()
}

fn spread(values: &[f64]) -> (f64, f64, f64) {
    if values.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    (
        stats::percentile(values, 50.0),
        stats::percentile(values, 95.0),
        values.iter().copied().fold(0.0, f64::max),
    )
}

fn delta(rows: &[&Sample], value: fn(&Sample) -> u64) -> u64 {
    rows.iter()
        .zip(rows.iter().skip(1))
        .map(|(before, now)| value(now).saturating_sub(value(before)))
        .sum()
}

fn seconds(rows: &[&Sample]) -> f64 {
    rows.last()
        .zip(rows.first())
        .map_or(0.0, |(last, first)| last.elapsed_s - first.elapsed_s)
        .max(1e-3)
}

fn per_second(count: u64, rows: &[&Sample]) -> f64 {
    count as f64 / seconds(rows)
}

fn gap_text(gaps: &[u64; 7]) -> String {
    let total: u64 = gaps.iter().sum();
    if total == 0 {
        return "n/a".to_string();
    }
    GAP_LABELS
        .iter()
        .enumerate()
        .map(|(index, label)| {
            let share = gaps[index] as f64 / total as f64 * 100.0;
            format!("{label} {share:.0}%")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) fn hot_set_md(rows: &[Sample], scenarios: &[ScenarioStats]) -> String {
    let mut md = String::from("## Hot sets (read per tick or per second against the live set)\n\n");
    md.push_str("| scenario | resource | hot p50 | hot p95 | hot peak | live peak (MiB) | budget (MiB) | live/budget |\n|---|---|---:|---:|---:|---:|---:|---:|\n");
    for scenario in scenarios.iter().filter(|scenario| scenario.name != "warmup") {
        let samples = scenario_rows(rows, &scenario.name);
        if samples.is_empty() {
            continue;
        }
        let budget = |value: fn(&Sample) -> usize| samples.last().map_or(0.0, |row| value(row) as f64 / MIB);
        let live = |value: fn(&Sample) -> usize| samples.iter().map(|row| value(row)).max().unwrap_or(0) as f64 / MIB;
        let bytes = |value: fn(&Sample) -> usize| {
            spread(&samples.iter().map(|row| value(row) as f64 / MIB).collect::<Vec<_>>())
        };
        let counts =
            |value: fn(&Sample) -> usize| spread(&samples.iter().map(|row| value(row) as f64).collect::<Vec<_>>());
        let rate = |value: fn(&Sample) -> u64| {
            let count = delta(&samples, value);
            (
                per_second(count, &samples) / MIB,
                per_second(count, &samples) / MIB,
                per_second(count, &samples) / MIB,
            )
        };
        let ratio = |hot: (f64, f64, f64), live: f64, budget: f64| {
            format!(
                "| {:.2} | {:.2} | {:.2} | {:.1} | {:.0} | {:.2} |",
                hot.0,
                hot.1,
                hot.2,
                live,
                budget,
                if budget > 0.0 { live / budget } else { 0.0 }
            )
        };
        md.push_str(&format!(
            "| {} | frozen cpu pixels (MiB read per tick) {}\n",
            scenario.name,
            ratio(
                bytes(|row| row.l0_resident_bytes),
                live(|row| row.cpu_pixels_bytes),
                budget(|row| row.gfx_cpu_pixel_budget)
            )
        ));
        md.push_str(&format!(
            "| {} | asset cache (distinct keys per frame; hot MiB p50/p95/peak) | {:.0} ({:.1}) | {:.0} ({:.1}) | {:.0} ({:.1}) | {:.1} | {:.0} | {:.2} |\n",
            scenario.name,
            counts(|row| row.asset_frame_touches).0,
            bytes(|row| row.asset_frame_touch_bytes).0,
            counts(|row| row.asset_frame_touches).1,
            bytes(|row| row.asset_frame_touch_bytes).1,
            counts(|row| row.asset_frame_touches).2,
            bytes(|row| row.asset_frame_touch_bytes).2,
            live(|row| row.texture_store_bytes),
            budget(|row| row.texture_store_budget),
            if budget(|row| row.texture_store_budget) > 0.0 {
                live(|row| row.texture_store_bytes) / budget(|row| row.texture_store_budget)
            } else {
                0.0
            }
        ));
        md.push_str(&format!(
            "| {} | command-time store (adoptions/s vs sync decodes/s) | - | - | {:.1} vs {:.1} | {:.1} exclusive / {:.1} shared | {:.0} | - |\n",
            scenario.name,
            per_second(delta(&samples, |row| row.aux_adoptions), &samples),
            per_second(delta(&samples, |row| row.aux_sync_loads), &samples),
            spread(&samples.iter().map(|row| row.aux_exclusive_bytes as f64 / MIB).collect::<Vec<_>>()).2,
            spread(&samples.iter().map(|row| row.aux_pinned_bytes as f64 / MIB).collect::<Vec<_>>()).2,
            budget(|_row| 16 * 1024 * 1024),
        ));
        md.push_str(&format!(
            "| {} | prefetch pool (MiB promoted per second) {}\n",
            scenario.name,
            ratio(
                rate(|row| row.prefetch_promote_bytes),
                live(|row| row.cpu_texture_prefetch),
                budget(|row| row.texture_prefetch_budget)
            )
        ));
        md.push_str(&format!(
            "| {} | gpu snapshots (MiB, no per-tick clock) | - | - | - | {:.1} | - | - |\n",
            scenario.name,
            live(|row| row.gfx_gpu_snapshot_bytes)
        ));
        md.push_str(&format!(
            "| {} | pcm cache (loads per second) | - | - | {:.1} | {:.1} | {:.0} | {:.2} |\n",
            scenario.name,
            per_second(
                delta(&samples, |row| row.pcm_hits).saturating_add(delta(&samples, |row| row.pcm_decodes)),
                &samples
            ),
            live(|row| row.pcm_cache_bytes),
            budget(|row| row.pcm_cap),
            if budget(|row| row.pcm_cap) > 0.0 {
                live(|row| row.pcm_cache_bytes) / budget(|row| row.pcm_cap)
            } else {
                0.0
            }
        ));
        md.push_str(&format!(
            "| {} | idle texture pool (MiB, hit rate below) | - | - | - | {:.1} | - | - |\n",
            scenario.name,
            live(|row| row.idle_pool_bytes)
        ));
        md.push_str(&format!(
            "| {} | sink surface pool (MiB pooled) | - | - | - | {:.1} | {:.0} | - |\n",
            scenario.name,
            live(|row| row.sink_pooled_bytes),
            budget(|row| row.sink_budget)
        ));
        md.push_str(&format!(
            "| {} | glyph atlas (uploads per second) | - | - | {:.1} | {:.2} | - | - |\n",
            scenario.name,
            per_second(delta(&samples, |row| row.atlas_uploads), &samples),
            live(|row| row.gpu_text),
        ));
    }
    md.push('\n');
    md.push_str("## Residency counters (per scenario)\n\n");
    md.push_str("| scenario | pixel evictions | pixel reloads (idle gap) | asset evictions | asset remigrations (idle gap) | asset resolve hit rate | prefetch hits/s (yielded/s) | decode saved ms/s | command-time decode ms (aux store, mean/load) | composite replay ms | pcm repeat rate | idle pool hit rate | sink pool hit rate |\n|---|---:|---|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|\n");
    for scenario in scenarios.iter().filter(|scenario| scenario.name != "warmup") {
        let samples = scenario_rows(rows, &scenario.name);
        if samples.is_empty() {
            continue;
        }
        let hit_rate = |hits: fn(&Sample) -> u64, misses: fn(&Sample) -> u64| {
            let hits = delta(&samples, hits);
            let total = hits.saturating_add(delta(&samples, misses));
            if total == 0 {
                "n/a".to_string()
            } else {
                format!("{:.1}%", hits as f64 / total as f64 * 100.0)
            }
        };
        let (pixel_evictions, asset_evictions) = (
            delta(&samples, |row| row.cpu_pixel_evictions),
            delta(&samples, |row| row.asset_evictions),
        );
        let (pixel_reloads, asset_remigrations) = (
            delta(&samples, |row| row.cpu_pixel_reloads),
            delta(&samples, |row| row.asset_remigrations),
        );
        let pixel_gaps = gap_delta(&samples, |row| row.pixel_reload_gaps);
        let asset_gaps = gap_delta(&samples, |row| row.asset_remig_gaps);
        let decode_us = delta(&samples, |row| row.aux_sync_decode_us);
        let sync_loads = delta(&samples, |row| row.aux_sync_loads);
        let prefetch_decoded = delta(&samples, |row| row.prefetch_decoded).max(1);
        let prefetch_decode_us = delta(&samples, |row| row.prefetch_decode_us);
        let prefetch_hits = delta(&samples, |row| row.prefetch_hits);
        let saved_ms = prefetch_hits as f64 * (prefetch_decode_us / prefetch_decoded) as f64 / 1000.0;
        let glyph_sheet_column = format!(
            "{} ({})",
            hit_rate(|row| row.glyph_sheet_hits, |row| row.glyph_sheet_decompressions),
            samples.last().map_or(0, |row| row.glyph_sheet_blocks)
        );
        let atlas_column = format!(
            "{} ({})",
            hit_rate(|row| row.atlas_hits, |row| row.atlas_uploads),
            samples.last().map_or(0, |row| row.atlas_entries)
        );
        let prefetch_column = format!(
            "{:.1} ({:.1})",
            per_second(prefetch_hits, &samples),
            per_second(delta(&samples, |row| row.prefetch_yielded), &samples)
        );
        md.push_str(&format!(
            "| {} | {pixel_evictions} | {pixel_reloads} ({}) | {asset_evictions} | {asset_remigrations} ({}) | {} | {:.1} | {:.1} | {:.1} ({:.2}) | {:.1} | {} | {} | {} | {} | {} |\n",
            scenario.name,
            gap_text(&pixel_gaps),
            gap_text(&asset_gaps),
            hit_rate(|row| row.asset_resolve_hits, |row| row.asset_sync_loads),
            prefetch_column,
            saved_ms / seconds(&samples),
            decode_us as f64 / 1000.0,
            if sync_loads > 0 { decode_us as f64 / sync_loads as f64 / 1000.0 } else { 0.0 },
            delta(&samples, |row| row.composite_execute_us) as f64 / 1000.0,
            hit_rate(|row| row.pcm_hits, |row| row.pcm_decodes),
            hit_rate(|row| row.idle_pool_hits, |row| row.idle_pool_misses),
            hit_rate(|row| row.sink_pool_reused, |row| row.sink_pool_created),
            glyph_sheet_column,
            atlas_column,
        ));
    }
    md.push('\n');
    md
}

fn gap_delta(samples: &[&Sample], gaps: fn(&Sample) -> [u64; 7]) -> [u64; 7] {
    let mut out = [0u64; 7];
    for (before, now) in samples.iter().zip(samples.iter().skip(1)) {
        for (slot, (now, before)) in out.iter_mut().zip(gaps(now).iter().zip(gaps(before).iter())) {
            *slot = slot.saturating_add(now.saturating_sub(*before));
        }
    }
    out
}

pub(crate) fn l0_verdict(rows: &[Sample]) -> Verdict {
    let derived = rows
        .iter()
        .map(|row| row.gfx_cpu_pixel_budget as u64)
        .max()
        .unwrap_or(0);
    let peak = rows.iter().map(|row| row.l0_resident_bytes as u64).max().unwrap_or(0);
    let live_peak = rows.iter().map(|row| row.cpu_pixels_bytes as u64).max().unwrap_or(0);
    Verdict {
        criterion: "frozen cpu pixels read per tick (L0) within the derived pixel budget".to_string(),
        status: if peak <= derived { Status::Pass } else { Status::Fail },
        detail: format!(
            "L0 peak {} MiB against the largest derived budget {} MiB (live peak {} MiB, which may exceed the budget while no store has released its pixels)",
            peak / MIB as u64,
            derived / MIB as u64,
            live_peak / MIB as u64
        ),
    }
}

pub(crate) fn cpu_pixels_slope_verdict(rows: &[Sample], cut: f64, limit: f64) -> Verdict {
    let slope = crate::report::slope_since_public(rows, cut, |row| row.cpu_pixels_bytes as f64);
    Verdict {
        criterion: "frozen cpu pixels steady state (whole run after warm-up)".to_string(),
        status: match slope {
            Some(value) if value <= limit => Status::Pass,
            Some(_) => Status::Fail,
            None => Status::Inconclusive,
        },
        detail: match slope {
            Some(value) => format!("cpu pixel bytes {value:+.2} MiB/min from {cut:.0}s on (limit {limit:.1})"),
            None => "fewer than four 8s windows after warm-up".to_string(),
        },
    }
}
