mod backend;
mod engine_options;
mod renderer;
mod report;

pub use backend::AudioOut;
pub use backend::Backend;
pub use backend::CompatMode;
pub use backend::FontChoice;
pub use backend::Lifecycle;
pub use engine_options::EngineOptions;
pub(super) use renderer::Renderer;
pub use report::DiagReport;
pub(super) use report::FrameDiagTotal;
pub use report::FrameOpSummary;
pub use report::FrameReport;
pub(super) use report::MovieAudioDelta;
pub(super) use report::Probe;
pub use report::RenderedFrame;
pub use report::WaitingTask;
pub use report::frame_total_to_diag;

use super::*;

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
