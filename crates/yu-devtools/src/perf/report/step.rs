use yu_format::json::Value as Json;

use super::json_num;
use super::json_obj;
use super::json_str;
use crate::perf::result::StepResult;
use crate::perf::sample::RenderSample;

fn render_sample_json(sample: RenderSample) -> Json {
    let p = sample.phases;
    let num = |n: u64| json_num(n as f64);
    json_obj(vec![
        ("frame", num(sample.frame)),
        ("render_ms", json_num(sample.render_ms)),
        ("plan_us", num(p.timing.plan_us)),
        ("encode_us", num(p.timing.encode_us)),
        ("submit_us", num(p.timing.submit_us)),
        ("readback_us", num(p.timing.readback_us)),
        ("tail_us", num(p.timing.tail_us)),
        ("image_and_copy_us", num(p.timing.image_us)),
        ("apply_copy_us", p.timing.apply_copy_us.map(num).unwrap_or(Json::Null)),
        ("image_ops", num(p.image_ops)),
        ("copy_ops", num(p.copy_ops)),
        ("text_us", num(p.timing.text_us)),
        ("text_cpu_readback_us", num(p.text.cpu_readback_us)),
        ("text_cpu_readbacks", num(p.text.cpu_readbacks)),
        ("decode_us", num(p.transfer.decode_us)),
        ("decode_bytes", num(p.transfer.decode_bytes)),
        ("asset_upload_us", num(p.timing.asset_upload_us)),
        ("upload_asset_bytes", num(p.transfer.upload_asset_bytes)),
        ("uploads", num(p.transfer.uploads)),
        ("upload_bytes", num(p.transfer.upload_bytes)),
        ("readback_bytes", num(p.transfer.readback_bytes)),
        ("copy_count", num(p.copy_count)),
        ("copy_bytes", num(p.transfer.copy_bytes)),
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

pub fn step_json(step: &StepResult) -> Json {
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
