use yu_gfx::Viewport;
#[cfg(feature = "wgpu-backend")]
use yu_render::wgpu::WgpuRenderer;

use crate::engine::Engine;
use crate::engine::FrameReport;
#[cfg(feature = "wgpu-backend")]
use crate::engine::Renderer;
use crate::project::Project;

impl Engine {
    pub fn viewport(&self) -> Viewport {
        self.viewport
    }

    pub fn identity(&self) -> &crate::identity::Identity {
        &self.identity
    }

    #[cfg(feature = "wgpu-backend")]
    pub fn wgpu_renderer(&self) -> Option<&WgpuRenderer> {
        match &self.renderer {
            Renderer::Wgpu(renderer) => Some(renderer),
            Renderer::Soft(_) => None,
        }
    }

    #[cfg(feature = "wgpu-backend")]
    pub fn wgpu_renderer_mut(&mut self) -> Option<&mut WgpuRenderer> {
        match &mut self.renderer {
            Renderer::Wgpu(renderer) => Some(renderer),
            Renderer::Soft(_) => None,
        }
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    pub fn last_report(&self) -> &FrameReport {
        &self.last_report
    }

    pub fn gfx_state(&self) -> Option<std::cell::Ref<'_, yu_gfx::GfxState>> {
        self.state.as_ref().map(|state| state.borrow())
    }
}
