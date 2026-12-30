use std::cell::RefCell;
use std::collections::BTreeMap;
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
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::plan;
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
        let text_gpu = tuning.text_gpu.then(text_gpu::TextGpuRenderer::new);
        let gpu_textures = TextureCache::new();
        let mut targets = TargetSet::new();
        targets.set_defer_enabled(tuning.snapshot_defer);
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
        Ok(Self {
            ctx,
            textures,
            gpu_textures,
            pipelines,
            exact_composer,
            targets,
            vertex_buffer: None,
            readback: ReadbackCache::new(),
            scale_readback: ReadbackCache::new(),
            snapshot_readback: ReadbackCache::new(),
            frame_copy_bytes: 0,
            frame_copy_count: 0,
            total_draw_calls: 0,
            surfaces: LayerSurfaces::new(),
            text_uploads: plan::TextUploads::default(),
            source_text_uploads: plan::TextUploads::default(),
            backbuffer: None,
            backbuffer_gpu: None,
            screen_surface: Rc::new(RefCell::new(None)),
            text: crate::core::TextComposer::with_tuning(tuning),
            text_gpu,
            snapshot_registry: Rc::new(RefCell::new(BTreeMap::new())),
            snapshot_registry_rev: std::cell::Cell::new(0),
            live_tex_scratch: std::collections::BTreeSet::new(),
            plan_scratch: plan::PlanScratch::default(),
            last_surface_released: 0,
            warm_requests: Default::default(),
            warm_uploads: Default::default(),
            last_phases: crate::core::RenderPhases::default(),
            tuning,
            screen_content: None,
        })
    }

    pub fn text_composer(&mut self) -> &mut crate::core::TextComposer {
        &mut self.text
    }

    #[must_use]
    pub fn text_atlas_pages(&self) -> (usize, usize) {
        self.text_gpu
            .as_ref()
            .map_or((0, 0), text_gpu::TextGpuRenderer::mask_pages)
    }

    #[must_use]
    pub fn render_phases(&self) -> crate::core::RenderPhases {
        self.last_phases
    }

    #[must_use]
    pub fn surface_stats(&self) -> crate::wgpu::surfaces::SurfaceStats {
        self.surfaces.stats()
    }

    #[must_use]
    pub fn has_snapshot(&self, id: CopyId) -> bool {
        self.targets.snapshot(id).is_some()
    }

    pub fn context(&self) -> &GpuContext {
        &self.ctx
    }

    pub fn adapter(&self) -> &AdapterSummary {
        &self.ctx.adapter_info
    }

    pub fn reset(&mut self) {
        self.backbuffer = None;
        self.backbuffer_gpu = None;
        self.screen_content = None;
        *self.screen_surface.borrow_mut() = None;
        self.surfaces.reset();
        for id in self.source_text_uploads.clear() {
            self.gpu_textures.remove(id, &mut self.pipelines);
        }
        for id in self.text_uploads.clear() {
            self.gpu_textures.remove(id, &mut self.pipelines);
        }
        if let Some(text_gpu) = &mut self.text_gpu {
            text_gpu.clear();
        }
        self.snapshot_registry.borrow_mut().clear();
        self.targets.clear_snapshots(&mut self.pipelines);
        self.targets.clear_offscreen(&mut self.pipelines);

        self.gpu_textures.clear_transient(&mut self.pipelines);
        self.pipelines.clear_runtime_groups();
        self.readback = ReadbackCache::new();

        self.text.clear_text_caches();
    }
}
