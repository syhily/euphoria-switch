use std::time::Duration;

use crate::core::RenderPhases;
use crate::core::TextureStore;
use crate::core::text::ComposeFrameStats;
use crate::wgpu::plan::CpuBaseInfo;
use crate::wgpu::plan::TextGpuStats;
use crate::wgpu::surfaces::SurfaceStats;

pub(crate) struct FramePhasesInput<'a> {
    pub(crate) copy_ops: u64,
    pub(crate) copy_time: Duration,
    pub(crate) image_ops: u64,
    pub(crate) stats: &'a SurfaceStats,
    pub(crate) t_ops: Duration,
    pub(crate) t_text: Duration,
    pub(crate) text_cpu_base_us: u64,
    pub(crate) text_cpu_info: &'a CpuBaseInfo,
    pub(crate) text_gpu_stats: &'a TextGpuStats,
    pub(crate) text_stats: &'a ComposeFrameStats,
    pub(crate) timing: bool,
    pub(crate) total: Duration,
    pub(crate) textures: &'a TextureStore,
}

pub(crate) fn build_frame_phases(input: FramePhasesInput<'_>) -> crate::core::RenderPhases {
    let FramePhasesInput {
        copy_ops,
        copy_time,
        image_ops,
        stats,
        t_ops,
        t_text,
        text_cpu_base_us,
        text_cpu_info,
        text_gpu_stats,
        text_stats,
        timing,
        total,
        textures,
    } = input;
    crate::core::RenderPhases {
        plan_us: total.as_micros() as u64,
        image_us: t_ops.as_micros() as u64,
        image_ops,
        copy_ops,
        apply_copy_us: timing.then_some(copy_time.as_micros() as u64),
        text_us: t_text.as_micros() as u64,
        snap_us: 0,
        copy_text_us: 0,
        rest_us: total.as_micros().saturating_sub(t_ops.as_micros() + t_text.as_micros()) as u64,
        text_bake_us: (text_stats.bake_ms * 1e3) as u64,
        text_hash_us: (text_stats.hash_ms * 1e3) as u64,
        text_paint_us: (text_stats.paint_ms * 1e3) as u64,
        text_base_us: (text_stats.base_ms * 1e3) as u64,
        text_cpu_base_us,
        text_cpu_readback_us: text_cpu_info.readback_us,
        text_cpu_readbacks: text_cpu_info.readbacks,
        text_cpu_asset_us: text_cpu_info.asset_us,
        text_cpu_asset_bytes: text_cpu_info.asset_bytes,
        text_cpu_cached: u64::from(text_stats.base_cache_hits),
        text_cpu_stores: u64::from(text_stats.base_cache_stores),
        text_gpu_layers: text_gpu_stats.layers,
        text_gpu_glyphs: text_gpu_stats.glyphs,
        text_gpu_draws: text_gpu_stats.draws,
        text_gpu_cached: text_gpu_stats.cached,
        text_gpu_fallback: text_gpu_stats.fallback,
        decode_us: textures.decode_stats().0,
        decode_bytes: textures.decode_stats().1,
        surface_passes: stats.surface_passes,
        blits: stats.blits,
        alias_hits: stats.alias_hits,
        reused_layers: stats.reused_layers,
        materialized: stats.materialized,
        cpu_fallbacks: stats.cpu_fallbacks,
        ..RenderPhases::default()
    }
}
