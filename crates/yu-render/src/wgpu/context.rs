use std::cell::RefCell;
use std::rc::Rc;

use yu_diag::Diag;
use yu_gfx::CopyId;

use crate::wgpu::AdapterSummary;
use crate::wgpu::GpuContext;
use crate::wgpu::ReadbackCache;
use crate::wgpu::TextureCache;
use crate::wgpu::TextureStore;
use crate::wgpu::WgpuRenderer;
use crate::wgpu::exact_compose;
use crate::wgpu::frame;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::resources;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::text_gpu;
use crate::wgpu::textures::TargetSet;

impl WgpuRenderer {
    pub fn new_with_context(textures: TextureStore, ctx: GpuContext) -> Result<Self, Diag> {
        Self::new_with_context_and_tuning(textures, ctx, Default::default())
    }

    pub fn new_with_context_and_tuning(
        textures: TextureStore,
        ctx: GpuContext,
        tuning: crate::core::RenderTuning,
    ) -> Result<Self, Diag> {
        Self::from_context(textures, ctx, tuning)
    }

    pub(super) fn from_context(
        textures: TextureStore,
        ctx: GpuContext,
        tuning: crate::core::RenderTuning,
    ) -> Result<Self, Diag> {
        let mut pipelines = PipelineCache::new(&ctx)?;

        if tuning.pipeline_prewarm {
            pipelines.prewarm(&ctx);
        }
        let text_gpu = text_gpu::TextGpuRenderer::new();
        let gpu_textures = TextureCache::new();
        let targets = TargetSet::new();
        let exact_composer = if tuning.exact_compute {
            let carry = if tuning.exact_carry_relaxed {
                exact_compose::ExactCarry::PerPixel
            } else {
                exact_compose::ExactCarry::Emulate
            };
            Some(exact_compose::ExactComposer::new(&ctx, carry)?)
        } else {
            None
        };
        let renderer = Self {
            textures,
            gpu: resources::GpuResources {
                ctx,
                pipelines,
                gpu_textures,
                targets,
                surfaces: LayerSurfaces::new(),
            },
            exact_composer,
            vertex_buffer: None,
            readback: ReadbackCache::new(),
            snapshot_readback: ReadbackCache::new(),
            scale_readback: ReadbackCache::new(),
            frame_copy_bytes: 0,
            frame_copy_count: 0,
            total_draw_calls: 0,
            text_uploads: frame::TextUploads::default(),
            source_text_uploads: frame::TextUploads::default(),
            backbuffer: None,
            backbuffer_gpu: None,
            screen_surface: Rc::new(RefCell::new(None)),
            text: Rc::new(RefCell::new(crate::core::TextComposer::with_tuning(tuning))),
            text_gpu: Rc::new(RefCell::new(text_gpu)),
            live_tex_scratch: std::collections::BTreeSet::new(),
            plan_scratch: frame::PlanScratch::default(),
            last_surface_released: 0,
            warm_requests: Default::default(),
            warm_uploads: Default::default(),
            last_phases: crate::core::RenderPhases::default(),
            tuning,
            screen_content: None,
            surface_sink: None,
            surface_state: None,
            surface_budget: None,
            last_surface: None,
        };
        #[cfg(target_os = "horizon")]
        let renderer = Self::with_horizon_budgets(renderer);
        Ok(renderer)
    }

    #[cfg(target_os = "horizon")]
    fn with_horizon_budgets(mut renderer: Self) -> Self {
        let texture_store = renderer.textures.budget_bytes();
        renderer.set_gpu_budgets(&crate::wgpu::GpuBudgets {
            texture_store,
            ..crate::wgpu::GpuBudgets::HORIZON
        });
        renderer
    }

    pub fn text_composer(&mut self) -> crate::driver::TextComposerRef<'_> {
        crate::driver::TextComposerRef::Shared(self.text.borrow_mut())
    }

    pub(crate) fn text_shared(&self) -> Rc<RefCell<crate::core::TextComposer>> {
        Rc::clone(&self.text)
    }

    pub(crate) fn text_gpu_shared(&self) -> Rc<RefCell<text_gpu::TextGpuRenderer>> {
        Rc::clone(&self.text_gpu)
    }

    #[must_use]
    pub fn text_atlas_pages(&self) -> (usize, usize) {
        text_gpu::TextGpuRenderer::mask_pages(&self.text_gpu.borrow())
    }

    #[must_use]
    pub fn render_phases(&self) -> crate::core::RenderPhases {
        self.last_phases
    }

    #[must_use]
    pub fn surface_stats(&self) -> crate::wgpu::surfaces::SurfaceStats {
        self.gpu.surfaces.stats()
    }

    #[must_use]
    pub fn has_snapshot(&self, id: CopyId) -> bool {
        self.gpu.targets.snapshot(id).is_some()
    }

    pub fn context(&self) -> &GpuContext {
        &self.gpu.ctx
    }

    #[must_use]
    pub fn gpu_textures(&self) -> &TextureCache {
        &self.gpu.gpu_textures
    }

    #[must_use]
    pub fn targets(&self) -> &TargetSet {
        &self.gpu.targets
    }

    pub fn adapter(&self) -> &AdapterSummary {
        &self.gpu.ctx.adapter_info
    }

    pub fn reset(&mut self) {
        if let Some(shared) = &self.surface_sink {
            shared.borrow_mut().reset();
        }
        self.backbuffer = None;
        self.backbuffer_gpu = None;
        self.screen_content = None;
        *self.screen_surface.borrow_mut() = None;
        self.gpu.surfaces.reset();
        for id in self.source_text_uploads.clear() {
            self.gpu.gpu_textures.remove(id, &mut self.gpu.pipelines);
        }
        for id in self.text_uploads.clear() {
            self.gpu.gpu_textures.remove(id, &mut self.gpu.pipelines);
        }
        self.text_gpu.borrow_mut().clear();
        self.gpu.targets.clear_snapshots(&mut self.gpu.pipelines);
        self.gpu.targets.clear_offscreen(&mut self.gpu.pipelines);

        self.gpu.gpu_textures.clear_transient(&mut self.gpu.pipelines);
        self.gpu.pipelines.clear_runtime_groups();
        if let Some(composer) = &self.exact_composer {
            composer.clear_bind_groups();
        }
        let _ = self.gpu.targets.take_retired();
        let _ = self.gpu.surfaces.take_retired();
        let _ = self.gpu.gpu_textures.take_retired();
        self.readback = ReadbackCache::new();

        self.text.borrow_mut().clear_text_caches();
    }
}
