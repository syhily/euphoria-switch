use std::sync::Arc;

use yu_render::core::Surface;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameReport {
    pub frame: u64,
    pub ops: u32,
    pub skipped: u32,
    pub executed: u32,
    pub passes: u32,
    pub layers: u32,
    pub active_layers: u32,
    pub visible: u32,
    pub tick_ms: f64,
    pub pump_ms: f64,
    pub render_ms: f64,
    pub rendered: bool,
    pub ms: f64,
    pub drawable: bool,
    pub clock_ms: u32,
    pub commands: u32,
    pub catch_up: yu_gfx::state::CatchUpStats,
}

impl FrameReport {
    pub(in crate::engine) fn empty(frame: u64) -> Self {
        Self {
            frame,
            ..Default::default()
        }
    }
}

pub struct RenderedFrame {
    pub surface: Arc<Surface>,
    pub report: FrameReport,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderSink {
    Offscreen,
    Skip,
}

pub(crate) struct FrameDiagTotal {
    pub(in crate::engine) severity: &'static str,
    pub(in crate::engine) total: u64,
    pub(in crate::engine) at: Vec<yu_gfx::DiagAt>,
    pub(in crate::engine) at_more: u64,
}

pub(in crate::engine) struct Probe {
    pub(in crate::engine) playing: bool,
    pub(in crate::engine) volume: i64,
    pub(in crate::engine) file: Option<Vec<u8>>,
    pub(in crate::engine) backend: &'static str,
    pub(in crate::engine) info: Option<yu_model::event::MovieAudioInfo>,
    pub(in crate::engine) samples: usize,
    pub(in crate::engine) written: Option<f64>,
}

pub(in crate::engine) struct MovieAudioDelta {
    pub(in crate::engine) pushed: u64,
    pub(in crate::engine) played: u64,
    pub(in crate::engine) dropped: u64,
    pub(in crate::engine) underrun: u64,
}
