use std::time::Duration;

use crate::core::RenderPhases;
use crate::core::RenderTiming;
use crate::core::RenderTransfer;
use crate::wgpu::surfaces::SurfaceStats;

pub(crate) struct FramePhasesInput<'a> {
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
        surface_passes: input.stats.surface_passes,
        blits: input.stats.blits,
        ..RenderPhases::default()
    }
}
