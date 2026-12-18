mod engine_options;
pub use engine_options::EngineOptions;
mod renderer;
pub(super) use renderer::Renderer;

use super::*;

pub trait AudioOut {
    fn attach(&mut self, state: Arc<Mutex<SoundState>>);

    fn detach(&mut self);

    fn latency_ms(&self) -> u32 {
        0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Soft,
    Wgpu,
}

impl Backend {
    pub fn parse(value: &str) -> Result<Self, Failure> {
        match value.trim().to_ascii_lowercase().as_str() {
            "soft" => Ok(Self::Soft),
            "wgpu" => Ok(Self::Wgpu),
            other => Err(Failure::usage(format!(
                "--backend accepts only soft|wgpu, got `{other}`"
            ))),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Backend::Soft => "soft",
            Backend::Wgpu => "wgpu",
        }
    }

    pub const fn code(self) -> u8 {
        match self {
            Backend::Soft => 0,
            Backend::Wgpu => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifecycle {
    Running,

    Finished,

    Exited { restart: bool },
}

impl Lifecycle {
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        !matches!(self, Lifecycle::Running)
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Lifecycle::Running => "running",
            Lifecycle::Finished => "finished",
            Lifecycle::Exited { .. } => "exited",
        }
    }

    #[must_use]
    pub const fn restart(self) -> bool {
        matches!(self, Lifecycle::Exited { restart: true })
    }

    #[must_use]
    pub const fn host_code(self) -> i32 {
        if self.is_terminal() {
            1
        } else {
            0
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FontChoice {
    #[default]
    Script,

    Family(String),

    HostFont(usize),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CompatMode {
    #[default]
    Auto,

    Strict,

    Loose,
}

impl CompatMode {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "strict" => Ok(Self::Strict),
            "loose" => Ok(Self::Loose),
            other => Err(format!(
                "unknown compat mode `{other}` (accepts auto|strict|loose only)"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Strict => "strict",
            Self::Loose => "loose",
        }
    }

    pub fn checksum_policy(self) -> ChecksumPolicy {
        match self {
            Self::Auto | Self::Strict => ChecksumPolicy::Strict,
            Self::Loose => ChecksumPolicy::Loose,
        }
    }
}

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
    pub(super) fn empty(frame: u64) -> Self {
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

pub struct FrameDiagTotal {
    pub(super) severity: &'static str,
    pub(super) total: u64,
    pub(super) at: Vec<yu_gfx::DiagAt>,
    pub(super) at_more: u64,
}

pub(super) struct Probe {
    pub(super) playing: bool,

    pub(super) volume: i64,

    pub(super) file: Option<Vec<u8>>,

    pub(super) backend: &'static str,

    pub(super) info: Option<yu_rt::event::MovieAudioInfo>,

    pub(super) samples: usize,

    pub(super) written: Option<f64>,
}

pub(super) struct MovieAudioDelta {
    pub(super) pushed: u64,
    pub(super) played: u64,
    pub(super) dropped: u64,
    pub(super) underrun: u64,
}

pub fn frame_total_to_diag(frame_diag: &yu_gfx::FrameDiag) -> yu_diag::Diag {
    let severity =
        yu_diag::Severity::parse_str(frame_diag.severity).unwrap_or(yu_diag::Severity::Recoverable);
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

pub fn text_paint(glyphs: Vec<yu_render::core::GlyphPlacement>) -> yu_gfx::state::TextPaint {
    Box::new(move |rgba, width, height| {
        for glyph in &glyphs {
            glyph
                .image
                .draw_onto(rgba, width, height, glyph.x, glyph.y, glyph.blend);
        }
    })
}

pub fn connect_command_text(
    state: &mut GfxState,
    composer: Rc<RefCell<yu_render::core::TextComposer>>,
) {
    state.set_text_rasterizer(move |draw| {
        let glyphs = composer.borrow_mut().collect_glyphs(draw).ok()?;
        Some(text_paint(glyphs))
    });
}
