use yu_gfx::Viewport;
#[cfg(feature = "wgpu-backend")]
use yu_render::wgpu::WgpuRenderer;

use crate::engine::Engine;
use crate::engine::FrameReport;
#[cfg(feature = "wgpu-backend")]
use crate::project::Project;

impl Engine {
    pub fn viewport(&self) -> Viewport {
        self.state
            .as_ref()
            .and_then(|state| state.try_borrow().ok())
            .map_or(self.render.viewport, |state| state.config.viewport)
    }

    pub fn identity(&self) -> &crate::identity::Identity {
        &self.identity
    }

    #[cfg(feature = "wgpu-backend")]
    pub fn wgpu_renderer(&self) -> Option<&WgpuRenderer> {
        self.render.renderer.as_wgpu()
    }

    #[cfg(feature = "wgpu-backend")]
    pub fn wgpu_renderer_mut(&mut self) -> Option<&mut WgpuRenderer> {
        self.render.renderer.as_wgpu_mut()
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    pub fn last_report(&self) -> &FrameReport {
        &self.report.last_report
    }

    pub fn catch_up_stats(&self) -> yu_gfx::state::CatchUpStats {
        self.report.last_catch_up
    }

    pub fn movie_bytes(&self) -> usize {
        self.vm.as_ref().map_or(0, |vm| vm.hosts.movie_bytes())
    }

    pub fn sound_bytes(&self) -> usize {
        self.vm.as_ref().map_or(0, |vm| vm.hosts.sound_bytes())
    }

    pub fn input_frames_retained(&self) -> usize {
        self.input.timeline.len()
    }

    pub fn auxiliary_texture_bytes(&self) -> (usize, usize) {
        let store = self.auxiliary_store.borrow();
        (store.resident_bytes(), store.budget_bytes())
    }

    pub fn auxiliary_residency(&self) -> yu_render::core::texture::AssetResidency {
        self.auxiliary_store.borrow().asset_residency()
    }

    pub fn sound_pcm_stats(&self) -> yu_sound::PcmStats {
        self.audio
            .sound
            .as_ref()
            .and_then(|shared| yu_sound::SoundState::try_lock(shared))
            .map_or_else(yu_sound::PcmStats::default, |sound| sound.pcm_stats())
    }

    pub fn gfx_state(&self) -> Option<std::cell::Ref<'_, yu_gfx::GfxState>> {
        self.state.as_ref().map(|state| state.borrow())
    }

    pub fn gfx_state_mut(&self) -> Option<std::cell::RefMut<'_, yu_gfx::GfxState>> {
        self.state.as_ref().map(|state| state.borrow_mut())
    }
}
