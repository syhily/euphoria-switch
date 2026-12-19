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
        &self.opts.entry
    }
    pub fn identity(&self) -> &crate::identity::Identity {
        &self.identity
    }
    pub fn uif_profile(&self) -> Option<&crate::uif::UifProfile> {
        self.uif.as_ref()
    }
    pub fn window_title(&self) -> String {
        let Some(uif) = self.uif.as_ref() else {
            return self.identity.window_title();
        };
        if let Some(title) = uif.window_title.as_deref() {
            return title.to_string();
        }
        let display = uif.apply_ui(self.identity.display_title());
        self.identity.window_title_for(&display)
    }
    pub fn backend(&self) -> &'static str {
        self.renderer.backend_name()
    }
    pub fn wgpu_renderer(&self) -> Option<&WgpuRenderer> {
        match &self.renderer {
            Renderer::Wgpu { renderer, .. } => Some(renderer),
            Renderer::Soft(_) => None,
        }
    }
    pub fn wgpu_renderer_mut(&mut self) -> Option<&mut WgpuRenderer> {
        match &mut self.renderer {
            Renderer::Wgpu { renderer, .. } => Some(renderer),
            Renderer::Soft(_) => None,
        }
    }
    pub fn project(&self) -> &Project {
        &self.project
    }
    pub fn frame(&self) -> u64 {
        self.frame
    }
    pub fn boot_ms(&self) -> f64 {
        self.boot_ms
    }
    pub fn events_drained(&self) -> u64 {
        self.events_drained
    }
    pub fn events_dropped(&self) -> u64 {
        self.vm.as_ref().map(|vm| vm.events_dropped()).unwrap_or(0)
    }
    pub fn last_report(&self) -> &FrameReport {
        &self.last_report
    }
    pub fn restart_requested(&self) -> bool {
        self.restart_requested
    }
    pub fn take_save_diags(&mut self) -> Vec<yu_diag::Diag> {
        self.save_host
            .as_ref()
            .map(|host| {
                host.state()
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .take_diags()
            })
            .unwrap_or_default()
    }
    pub fn gfx_state(&self) -> Option<std::cell::Ref<'_, yu_gfx::GfxState>> {
        self.state.as_ref().map(|state| state.borrow())
    }
    pub fn set_unfused(&mut self, enabled: bool) {
        if let Some(vm) = self.vm.as_mut() {
            vm.set_unfused(enabled);
        }
    }
    pub fn enable_graphics_profile(&mut self) {
        if self.graphics_profile.is_none() {
            self.graphics_profile = self.vm.as_mut().map(crate::graphics_profile::attach);
        }
    }
    pub fn set_native_profile(&mut self, enabled: bool) {
        if let Some(vm) = &mut self.vm {
            vm.set_native_profile(enabled);
        }
    }
    pub fn take_native_profile(&mut self) -> Option<yu_vm::vm::NativeProfile> {
        self.vm.as_mut()?.take_native_profile()
    }
}
