use std::time::Duration;

use crate::core::RenderPhases;
use crate::core::TextureStore;
use crate::core::text::ComposeFrameStats;
use crate::wgpu::plan::CpuBaseInfo;
use crate::wgpu::plan::TextGpuStats;
use crate::wgpu::surfaces::SurfaceStats;
pub(crate) fn build_frame_phases(
    copy_ops: u64,
    copy_time: Duration,
    image_ops: u64,
    stats: &SurfaceStats,
    t_ops: Duration,
    t_text: Duration,
    text_cpu_base_us: u64,
    text_cpu_info: &CpuBaseInfo,
    text_gpu_stats: &TextGpuStats,
    text_stats: &ComposeFrameStats,
    timing: bool,
    total: Duration,
    textures: &TextureStore,
) -> crate::core::RenderPhases {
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
