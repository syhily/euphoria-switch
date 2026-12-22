use yu_gfx::CompositorFrame;
use yu_render::core::RenderReport;

use crate::engine::Engine;
use crate::engine::Renderer;

impl Engine {
    pub fn last_frame(&self) -> Option<&CompositorFrame> {
        self.last_frame.as_ref()
    }

    pub fn render_report(&self) -> Option<&RenderReport> {
        self.last_render.as_deref()
    }

    pub fn gpu_resource_counts(&self) -> Option<(usize, usize, usize)> {
        match &self.renderer {
            Renderer::Wgpu(renderer) => Some(renderer.resource_counts()),
            Renderer::Soft(_) => None,
        }
    }

    pub fn target_bytes(&self) -> Option<usize> {
        match &self.renderer {
            Renderer::Wgpu(renderer) => Some(renderer.target_bytes()),
            Renderer::Soft(_) => None,
        }
    }

    pub fn frame_build_ms(&self) -> f64 {
        self.last_frame_build_ms
    }
}
