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
    pub graphics_host: Option<Arc<crate::graphics_profile::GraphicsProfile>>,
    pub pump_profile: Option<Arc<crate::graphics_profile::PumpSample>>,
    pub tick_preload_ms: f64,
    pub render_ms: f64,
    pub rendered: bool,
    pub ms: f64,
    pub drawable: bool,

    pub clock_ms: u32,

    pub lag_ms: u32,

    pub commands: u32,

    pub sound_decode_ms: f64,

    pub sound_stream_ms: f64,

    pub sound_decodes: u32,

    pub sound_stream_frames: u32,

    pub sound_underruns: u32,

    pub sound_seeks: u32,
    pub sound_slow_seeks: u32,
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FrameOpSummary {
    pub screen_passes: usize,
    pub offscreen_passes: usize,
    pub texture_passes: usize,
    pub layer_ops: usize,
    pub group_ops: usize,
    pub transition_ops: usize,
    pub mask_ops: usize,
    pub copy_ops: usize,
    pub image_ops: usize,

    pub image_actions: Vec<(String, usize)>,

    pub image_log_len: usize,
    pub copy_log_len: usize,
    pub layer_nodes: usize,

    pub top_targets: Vec<(String, usize)>,

    pub screen_layers: Vec<String>,

    pub image_chain: Vec<String>,

    pub image_log_all: Vec<String>,

    pub copy_chain: Vec<String>,

    pub sprite_layers: Vec<String>,

    pub transition_chain: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitingTask {
    pub id: String,
    pub main: bool,
    pub script: u32,
    pub pc: u32,
    pub wait_frames: u32,
    pub deadline_ms: Option<u32>,
    pub text_rest: bool,
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct DiagReport {
    pub frame: u64,

    pub waiting_tasks: Vec<WaitingTask>,

    pub unimplemented_cmds: Vec<(String, u64)>,

    pub script_errors: Vec<String>,

    pub diags: Vec<yu_diag::Diag>,
    pub sound_layers: usize,
    pub save_slots: usize,
    pub save_reservations: usize,
    pub save_calls: u64,
    pub load_calls: u64,
    pub saveend_calls: u64,
    pub fileact_calls: u64,

    pub sound_diags_dropped: u64,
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

pub fn frame_total_to_diag(frame_diag: &yu_gfx::FrameDiag) -> yu_diag::Diag {
    let severity = yu_diag::Severity::parse(frame_diag.severity).unwrap_or(yu_diag::Severity::Recoverable);
    let where_ = match frame_diag.at.first() {
        Some(at) => yu_diag::Loc::script(at.script.clone(), None, at.pc, at.cmd.clone()),
        None => yu_diag::Loc::None,
    };
    let detail = if frame_diag.command.is_empty() {
        frame_diag.detail.clone()
    } else {
        format!("{}: {}", frame_diag.command, frame_diag.detail)
    };
    yu_diag::Diag::from_fields(yu_diag::DiagFields {
        code: std::borrow::Cow::Owned(frame_diag.code.clone()),
        severity,
        boundary: yu_diag::Boundary::Domain,
        where_,
        detail,
        causes: Vec::new(),
    })
}
