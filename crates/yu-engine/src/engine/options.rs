mod backend;
mod renderer;
mod report;
mod trace;

use std::cell::RefCell;
use std::rc::Rc;

pub use backend::AudioOut;
pub use backend::Backend;
pub use backend::CompatMode;
pub use backend::FontChoice;
pub use backend::Lifecycle;
pub(super) use renderer::Renderer;
pub use report::DiagReport;
pub(super) use report::FrameDiagTotal;
pub use report::FrameOpSummary;
pub use report::FrameReport;
pub(super) use report::MovieAudioDelta;
pub(super) use report::Probe;
pub use report::RenderedFrame;
pub use report::WaitingTask;
pub use trace::FrameSelection;
pub use trace::TraceConfig;
use yu_gfx::GfxState;
use yu_render::wgpu::GpuBackend;

use crate::host_paths::HostPathOverrides;

pub fn text_paint(glyphs: Vec<yu_render::core::GlyphPlacement>) -> yu_gfx::state::TextPaint {
    Box::new(move |rgba, width, height| {
        for glyph in &glyphs {
            glyph
                .image
                .draw_onto(rgba, width, height, glyph.x, glyph.y, glyph.blend);
        }
    })
}

pub fn connect_command_text(state: &mut GfxState, composer: Rc<RefCell<yu_render::core::TextComposer>>) {
    state.set_text_rasterizer(move |draw| {
        let glyphs = composer.borrow_mut().collect_glyphs(draw).ok()?;
        Some(text_paint(glyphs))
    });
}

#[derive(Clone, Debug)]
pub struct EngineOptions {
    pub backend: Backend,
    pub entry: String,
    pub record_events: bool,
    pub fps: u32,
    pub local_time: Option<yu_model::clock::HostLocalTime>,
    pub debug_mode: bool,
    pub screen_color: u32,
    pub dx_mode: u32,
    pub os_sound: bool,
    pub media_readonly: bool,
    pub reconcile: bool,
    pub save_root: Option<std::path::PathBuf>,
    pub math3d_position_scale: Option<f64>,
    pub gpu_context: Option<yu_render::wgpu::GpuContext>,
    pub font_bytes: Vec<std::sync::Arc<Vec<u8>>>,
    pub warm_text: bool,
    pub render: bool,
    pub tuning: yu_render::core::RenderTuning,
    pub gpu_backend: GpuBackend,
    pub gpu_adapter: Option<String>,
    pub path_overrides: HostPathOverrides,
    pub font: FontChoice,
    pub font_lock: bool,
    pub host_fonts_only: bool,
    pub script_key: Option<[u8; 4]>,
    pub with_icon: bool,
    pub patch: crate::patch::PatchSelection,
    pub translate: Option<std::path::PathBuf>,
    pub translate_bytes: Option<Vec<u8>>,
    pub subtitle_store: Option<crate::subtitles::SubtitleStore>,
    pub true_names: bool,
    pub movie_backend: yu_model::event::MovieBackend,
    pub movie_external_factory: Option<yu_model::event::MovieHostFactory>,
    pub compat: CompatMode,
    pub trace: TraceConfig,
}

impl Default for EngineOptions {
    fn default() -> Self {
        Self {
            render: true,
            tuning: yu_render::core::RenderTuning::default(),
            gpu_backend: GpuBackend::Auto,
            gpu_adapter: None,
            backend: Backend::Soft,
            entry: "SYSTEM_START".to_string(),
            record_events: false,
            fps: 60,
            local_time: None,
            debug_mode: false,
            screen_color: 32,
            dx_mode: 0,
            os_sound: true,
            media_readonly: false,
            reconcile: false,
            save_root: None,
            math3d_position_scale: None,
            gpu_context: None,
            font_bytes: Vec::new(),
            warm_text: false,
            path_overrides: HostPathOverrides::default(),
            font: FontChoice::Script,
            font_lock: false,
            host_fonts_only: false,
            script_key: None,
            with_icon: false,
            patch: crate::patch::PatchSelection::default(),
            translate: None,
            translate_bytes: None,
            subtitle_store: None,
            true_names: false,
            movie_backend: yu_model::event::MovieBackend::Auto,
            movie_external_factory: None,
            compat: CompatMode::Auto,
            trace: TraceConfig::default(),
        }
    }
}

impl EngineOptions {
    pub fn frame_ms(&self) -> u32 {
        match 1000u32.checked_div(self.fps) {
            Some(value) => value.max(1),
            None => 16,
        }
    }
}
