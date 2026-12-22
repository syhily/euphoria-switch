use std::time::Duration;

use crate::core::RenderPhases;
use crate::core::RenderTiming;
use crate::core::RenderTransfer;
use crate::wgpu::surfaces::SurfaceStats;

pub(crate) struct FramePhasesInput<'a> {
    pub(crate) copy_ops: u64,
    pub(crate) image_ops: u64,
    pub(crate) stats: &'a SurfaceStats,
    pub(crate) total: Duration,
}

pub(crate) fn build_frame_phases(input: FramePhasesInput<'_>) -> RenderPhases {
    RenderPhases {
        timing: RenderTiming {
            plan_us: input.total.as_micros() as u64,
            ..RenderTiming::default()
        },
        transfer: RenderTransfer::default(),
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
