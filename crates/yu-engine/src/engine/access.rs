use yu_gfx::Viewport;
use yu_render::wgpu::WgpuRenderer;

use crate::engine::Engine;
use crate::engine::FrameReport;
use crate::engine::Renderer;
use crate::project::Project;

impl Engine {
    pub fn viewport(&self) -> Viewport {
        self.viewport
    }
    pub fn entry(&self) -> &str {
        "SYSTEM_START"
    }
    pub fn identity(&self) -> &crate::identity::Identity {
        &self.identity
    }
    pub fn backend(&self) -> &'static str {
        self.renderer.backend_name()
    }
    pub fn wgpu_renderer(&self) -> Option<&WgpuRenderer> {
        match &self.renderer {
            Renderer::Wgpu(renderer) => Some(renderer),
            Renderer::Soft(_) => None,
        }
    }
    pub fn wgpu_renderer_mut(&mut self) -> Option<&mut WgpuRenderer> {
        match &mut self.renderer {
            Renderer::Wgpu(renderer) => Some(renderer),
            Renderer::Soft(_) => None,
        }
    }
    pub fn project(&self) -> &Project {
        &self.project
    }
    pub fn frame(&self) -> u64 {
        self.frame
    }

    pub fn events_drained(&self) -> u64 {
        self.events_drained
    }
    pub fn events_dropped(&self) -> u64 {
        self.vm.as_ref().map_or(0, |vm| vm.events_dropped())
    }
    pub fn last_report(&self) -> &FrameReport {
        &self.last_report
    }

    pub fn gfx_state(&self) -> Option<std::cell::Ref<'_, yu_gfx::GfxState>> {
        self.state.as_ref().map(|state| state.borrow())
    }
    pub fn set_unfused(&mut self, enabled: bool) {
        if let Some(vm) = self.vm.as_mut() {
            vm.set_unfused(enabled);
        }
    }
}
