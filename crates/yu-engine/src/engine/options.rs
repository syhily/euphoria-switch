mod backend;
mod report;

use std::cell::RefCell;
use std::rc::Rc;

pub use backend::AudioOut;
pub use backend::FontChoice;
pub use backend::Lifecycle;
pub(super) use report::FrameDiagTotal;
pub use report::FrameReport;
pub(super) use report::MovieAudioDelta;
pub(super) use report::Probe;
pub use report::RenderSink;
pub use report::RenderedFrame;
use yu_gfx::GfxState;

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
    state.text.set_text_rasterizer(move |request| match request {
        yu_gfx::state::TextPaintRequest::Draw(draw) => {
            let glyphs = composer.borrow_mut().collect_glyphs(draw).ok()?;
            Some(text_paint(glyphs))
        }
        yu_gfx::state::TextPaintRequest::Layout(layout) => {
            let layout = layout.clone();
            let composer = Rc::clone(&composer);
            Some(Box::new(move |rgba, width, height| {
                composer.borrow_mut().paint_layout(rgba, width, height, &layout);
            }))
        }
    });
}

#[derive(Clone, Debug)]
pub struct EngineOptions {
    pub local_time: Option<yu_model::clock::HostLocalTime>,
    pub save_root: Option<std::path::PathBuf>,
    #[cfg(feature = "wgpu-backend")]
    pub gpu_context: Option<yu_render::wgpu::GpuContext>,
    pub font_bytes: Vec<std::sync::Arc<Vec<u8>>>,
    pub warm_text: bool,
    pub render: bool,
    pub tuning: yu_render::core::RenderTuning,
    pub path_overrides: HostPathOverrides,
    pub font: FontChoice,
    pub glyph_sheet: Option<yu_font::SheetBytes>,
    pub yusub: Option<Vec<u8>>,
    pub subtitle_store: Option<crate::subtitles::SubtitleStore>,
}

impl Default for EngineOptions {
    fn default() -> Self {
        Self {
            render: true,
            tuning: yu_render::core::RenderTuning::default(),
            local_time: None,
            save_root: None,
            #[cfg(feature = "wgpu-backend")]
            gpu_context: None,
            font_bytes: Vec::new(),
            warm_text: false,
            path_overrides: HostPathOverrides::default(),
            font: FontChoice::Script,
            glyph_sheet: None,
            yusub: None,
            subtitle_store: None,
        }
    }
}
