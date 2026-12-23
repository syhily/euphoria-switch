use yu_gfx::CompositorFrame;
use yu_render::core::RenderReport;

use crate::engine::Engine;

impl Engine {
    pub fn last_frame(&self) -> Option<&CompositorFrame> {
        self.last_frame.as_ref()
    }

    pub fn render_report(&self) -> Option<&RenderReport> {
        self.last_render.as_deref()
    }

    pub fn frame_build_ms(&self) -> f64 {
        self.last_frame_build_ms
    }
}
