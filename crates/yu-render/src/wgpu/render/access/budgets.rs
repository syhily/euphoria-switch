use crate::wgpu::ReadbackCache;
use crate::wgpu::WgpuRenderer;
use crate::wgpu::render::access::VERTEX_BUDGET_BYTES;
use crate::wgpu::textures::TOTAL_TARGET_BUDGET;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GpuBudgets {
    pub targets: usize,

    pub renderer_surfaces: usize,

    pub sink_surfaces: usize,

    pub texture_store: usize,

    pub sink_inputs: usize,

    pub text_layers: usize,

    pub glyph_atlas: usize,

    pub idle_textures: usize,
}

impl WgpuRenderer {
    pub fn set_gpu_budget(&mut self, bytes: usize) {
        TOTAL_TARGET_BUDGET.store(bytes, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn target_bytes(&self) -> (usize, usize) {
        (
            self.gpu.targets.allocated_bytes(),
            self.gpu.targets.total_budget_bytes(),
        )
    }

    #[must_use]
    pub fn gpu_budgets(&self) -> GpuBudgets {
        let text = self.text_gpu.borrow().budgets();
        GpuBudgets {
            targets: self.gpu.targets.total_budget_bytes(),
            renderer_surfaces: self.gpu.surfaces.budget(),
            sink_surfaces: self
                .surface_sink
                .as_ref()
                .map_or(0, |shared| shared.borrow().surface_budget()),
            texture_store: self.textures.budget_bytes(),
            sink_inputs: self
                .surface_sink
                .as_ref()
                .map_or(0, |shared| shared.borrow().input_budget()),
            text_layers: text.0,
            glyph_atlas: text.1,
            idle_textures: self.gpu.gpu_textures.idle_budget(),
        }
    }

    pub fn set_gpu_budgets(&mut self, budgets: &GpuBudgets) {
        TOTAL_TARGET_BUDGET.store(budgets.targets, std::sync::atomic::Ordering::Relaxed);
        self.surface_budget = Some(budgets.sink_surfaces);
        self.gpu.surfaces.set_budget(Some(budgets.renderer_surfaces));
        self.textures.set_budget_bytes(budgets.texture_store);
        self.text_gpu
            .borrow_mut()
            .set_budgets(budgets.text_layers, budgets.glyph_atlas);
        self.gpu.gpu_textures.set_idle_budget(budgets.idle_textures);
        if let Some(shared) = &self.surface_sink {
            let mut sink = shared.borrow_mut();
            sink.set_surface_budget(Some(budgets.sink_surfaces));
            sink.set_input_budget(budgets.sink_inputs);
            sink.set_idle_budget(budgets.idle_textures);
        }
        self.readback = ReadbackCache::new();
        self.snapshot_readback = ReadbackCache::new();
        self.vertex_buffer = None;
    }

    pub fn gpu_memory_cap(&self) -> usize {
        let budgets = self.gpu_budgets();
        budgets.targets
            + budgets.renderer_surfaces
            + budgets.sink_surfaces
            + budgets.texture_store
            + budgets.idle_textures * 2
            + budgets.sink_inputs
            + budgets.text_layers
            + budgets.glyph_atlas
            + crate::wgpu::surfaces::MAX_SURFACE_BYTES * 4
            + VERTEX_BUDGET_BYTES * 2
    }
}

impl GpuBudgets {
    pub fn total(&self) -> usize {
        self.targets
            + self.renderer_surfaces
            + self.sink_surfaces
            + self.texture_store
            + self.sink_inputs
            + self.text_layers
            + self.glyph_atlas
            + self.idle_textures * 2
    }
}
