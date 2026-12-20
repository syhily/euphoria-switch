use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use yu_diag::Diag;
use yu_gfx::CopyId;

use crate::wgpu::AdapterSummary;
use crate::wgpu::DeviceOptions;
use crate::wgpu::GpuContext;
use crate::wgpu::ReadbackCache;
use crate::wgpu::TextureCache;
use crate::wgpu::TextureInventory;
use crate::wgpu::TextureStore;
use crate::wgpu::WgpuRenderer;
use crate::wgpu::device::backend_name;
use crate::wgpu::exact_compose;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::plan;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::text_gpu;
use crate::wgpu::textures::TargetSet;

impl WgpuRenderer {
    pub fn new(textures: TextureStore) -> Result<Self, Diag> {
        Self::new_with_options(textures, &DeviceOptions::default())
    }

    pub fn new_with_context(textures: TextureStore, ctx: GpuContext) -> Result<Self, Diag> {
        Self::new_with_context_and_tuning(textures, ctx, Default::default())
    }

    pub fn new_with_options(textures: TextureStore, options: &DeviceOptions) -> Result<Self, Diag> {
        Self::new_with_options_and_tuning(textures, options, Default::default())
    }

    pub fn new_with_context_and_tuning(
        textures: TextureStore,
        ctx: GpuContext,
        tuning: crate::core::RenderTuning,
    ) -> Result<Self, Diag> {
        Self::from_context(textures, ctx, tuning)
    }

    pub fn new_with_options_and_tuning(
        textures: TextureStore,
        options: &DeviceOptions,
        tuning: crate::core::RenderTuning,
    ) -> Result<Self, Diag> {
        let ctx = GpuContext::new(options)?;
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
        let text_gpu = if ctx.text_storage && tuning.text_gpu {
            match text_gpu::TextGpuRenderer::new(&ctx) {
                Ok(renderer) => Some(renderer),
                Err(diag) => {
                    log::warn!(
                        target: "yu-render",
                        "[text-gpu] disabled, falling back to CPU composition: {}",
                        diag.detail
                    );
                    None
                }
            }
        } else {
            None
        };
        let gpu_textures = TextureCache::new();
        let mut targets = TargetSet::new();
        targets.set_defer_enabled(tuning.snapshot_defer);
        let exact_composer = exact_compose::ExactComposer::new(&ctx)?;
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
            force_bilinear_scale: tuning.bilinear_scale,
            tuning,
        })
    }

    pub fn with_text_source(mut self, source: yu_font::FontSource) -> Self {
        self.text = crate::core::TextComposer::with_source(source);
        self
    }

    pub fn text_composer(&mut self) -> &mut crate::core::TextComposer {
        &mut self.text
    }

    pub fn set_render_timing(&mut self, enabled: bool) {
        self.tuning.render_timing = enabled;
    }

    #[must_use]
    pub fn render_phases(&self) -> crate::core::RenderPhases {
        self.last_phases
    }

    #[must_use]
    pub fn resource_counts(&self) -> (usize, usize, usize) {
        (
            self.surfaces.stats().live_surfaces,
            self.targets.offscreen_count(),
            self.targets.snapshot_count(),
        )
    }

    #[must_use]
    pub fn texture_inventory(&self) -> TextureInventory {
        let mut ids = rustc_hash::FxHashSet::default();
        let mut bytes = 0;
        let mut visit = |id, size| {
            if ids.insert(id) {
                bytes += size;
            }
        };
        self.surfaces.visit_textures(&mut visit);
        self.targets.visit_textures(&mut visit);
        self.gpu_textures.visit_textures(&mut visit);
        self.source_text_uploads.visit_textures(&mut visit);
        self.text_uploads.visit_textures(&mut visit);
        let registry = self.snapshot_registry.borrow();
        for tex in registry.values() {
            visit(tex.id, tex.bytes());
        }
        let (pages, page_bytes) = self.text_gpu.as_ref().map_or((0, 0), |text| {
            text.visit_textures(&mut visit);
            text.atlas_usage()
        });
        let mut frozen = self.targets.materialized_ids();
        frozen.extend(registry.keys().copied());
        TextureInventory {
            textures: ids.len() + pages,
            bytes: bytes + page_bytes,
            frozen_versions: frozen.len(),
            registered_versions: registry.len(),
            surface_owner_ids: self.surfaces.owned_count(),
            uploads: self.gpu_textures.total_uploads,
            upload_bytes: self.gpu_textures.total_upload_bytes,
            asset_upload_bytes: self.gpu_textures.asset_upload_bytes,
        }
    }

    #[must_use]
    pub fn surface_stats(&self) -> crate::wgpu::surfaces::SurfaceStats {
        self.surfaces.stats()
    }

    #[must_use]
    pub fn target_bytes(&self) -> usize {
        self.targets.allocated_bytes() + self.surfaces.total_bytes()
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

    pub fn backend(&self) -> &'static str {
        backend_name(self.ctx.backend)
    }

    pub fn reset(&mut self) {
        self.backbuffer = None;
        self.backbuffer_gpu = None;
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
