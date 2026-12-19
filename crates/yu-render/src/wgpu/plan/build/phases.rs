use std::time::Duration;

use crate::core::RenderPhases;
use crate::core::RenderTiming;
use crate::core::RenderTransfer;
use crate::core::TextRenderPhases;
use crate::core::TextureStore;
use crate::wgpu::plan::CpuBaseInfo;
use crate::wgpu::surfaces::SurfaceStats;

pub(crate) struct FramePhasesInput<'a> {
    pub(crate) copy_ops: u64,
    pub(crate) copy_time: Duration,
    pub(crate) image_ops: u64,
    pub(crate) stats: &'a SurfaceStats,
    pub(crate) t_ops: Duration,
    pub(crate) t_text: Duration,
    pub(crate) text_cpu_info: &'a CpuBaseInfo,
    pub(crate) timing: bool,
    pub(crate) total: Duration,
    pub(crate) textures: &'a TextureStore,
}

pub(crate) fn build_frame_phases(input: FramePhasesInput<'_>) -> RenderPhases {
    let (decode_us, decode_bytes) = input.textures.decode_stats();
    RenderPhases {
        timing: RenderTiming {
            plan_us: input.total.as_micros() as u64,
            image_us: input.t_ops.as_micros() as u64,
            text_us: input.t_text.as_micros() as u64,
            apply_copy_us: input.timing.then_some(input.copy_time.as_micros() as u64),
            ..RenderTiming::default()
        },
        text: TextRenderPhases {
            cpu_readback_us: input.text_cpu_info.readback_us,
            cpu_readbacks: input.text_cpu_info.readbacks,
        },
        transfer: RenderTransfer {
            decode_us,
            decode_bytes,
            ..RenderTransfer::default()
        },
        image_ops: input.image_ops,
        copy_ops: input.copy_ops,
        surface_passes: input.stats.surface_passes,
        blits: input.stats.blits,
        alias_hits: input.stats.alias_hits,
        reused_layers: input.stats.reused_layers,
        materialized: input.stats.materialized,
        cpu_fallbacks: input.stats.cpu_fallbacks,
        ..RenderPhases::default()
    }
}
