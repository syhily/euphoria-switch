#![forbid(unsafe_code)]
#![allow(clippy::result_large_err)]

pub mod device;
pub mod passes;
pub mod pipelines;
pub(crate) mod plan;
pub mod readback;
mod shaders;
pub mod surfaces;
mod text_gpu;
pub mod textures;

pub use device::{AdapterSummary, AndroidNdkDisplay, DeviceOptions, GpuBackend, GpuContext};
pub use readback::ReadbackCache;
pub use textures::{GpuTexture, RenderTarget, TextureCache};

pub use crate::core::{AssetIssue, RenderReport, SkippedOp, Surface, TextureStore};

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use yu_gfx::{BlendMode, CompositorFrame, CopyId, Viewport};
use yu_log::Diag;

use crate::wgpu::device::backend_name;
use crate::wgpu::passes::PlannedTarget;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::textures::{TargetSet, Vertex};

/// Renderer-owned textures, counted once per physical ID plus dedicated glyph pages.
/// Bytes are pixel payloads; driver overhead and in-flight command buffers are excluded.
#[derive(Clone, Copy, Debug, Default)]
pub struct TextureInventory {
    pub textures: usize,
    pub bytes: usize,
    pub frozen_versions: usize,
    pub registered_versions: usize,
    pub surface_owner_ids: usize,
    pub uploads: u64,
    pub upload_bytes: u64,
    pub asset_upload_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct GpuStats {
    pub adapter: AdapterSummary,

    pub draw_calls: u64,

    pub texture_uploads: u64,

    pub upload_bytes: u64,

    pub total_texture_uploads: u64,

    pub total_upload_bytes: u64,

    pub pipelines_created: u64,

    pub bind_groups_created: u64,

    pub pipelines: usize,

    pub bind_groups: usize,

    pub cached_textures: usize,

    pub offscreen_targets: usize,

    pub layer_composites: usize,

    pub vertex_bytes: u64,

    pub readback_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct WgpuRenderOutput {
    pub surface: Arc<Surface>,

    pub report: RenderReport,
    pub stats: GpuStats,
}

pub struct StreamingFrameOutput {
    pub surface: Arc<Surface>,
    pub report: RenderReport,
    pub stats: GpuStats,
    pub screen_id: u64,
    pub screen_width: u32,
    pub screen_height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScaleFilter {
    Sharp,

    Bicubic,
}

struct VertexBufferSlot {
    buffer: wgpu::Buffer,
    capacity: u64,
}

struct WgpuSnapshotSource {
    ctx: GpuContext,
    readback: readback::ReadbackCache,
    registry: Rc<RefCell<BTreeMap<CopyId, Rc<surfaces::TexRef>>>>,

    screen_surface: Rc<RefCell<Option<surfaces::TexRef>>>,
}

impl crate::core::SnapshotSource for WgpuSnapshotSource {
    fn read(&mut self, id: CopyId) -> Option<Surface> {
        let (width, height, texture) = {
            let registry = self.registry.borrow();
            let target = registry.get(&id)?;
            (target.width, target.height, target.texture.clone())
        };
        let encoder = self
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu snapshot source"),
            });
        self.readback
            .read_now(&self.ctx, &texture, width, height, encoder)
            .ok()
    }

    fn read_screen(&mut self) -> Option<Surface> {
        let (width, height, texture) = {
            let screen = self.screen_surface.borrow();
            let target = screen.as_ref()?;
            (target.width, target.height, target.texture.clone())
        };
        let encoder = self
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu screen source"),
            });
        let mut surface = self
            .readback
            .read_now(&self.ctx, &texture, width, height, encoder)
            .ok()?;
        force_opaque(&mut surface);
        Some(surface)
    }
}

pub struct WgpuRenderer {
    ctx: GpuContext,
    textures: TextureStore,
    gpu_textures: TextureCache,
    pipelines: PipelineCache,
    targets: TargetSet,
    vertex_buffer: Option<VertexBufferSlot>,
    readback: ReadbackCache,

    scale_readback: ReadbackCache,

    snapshot_readback: ReadbackCache,

    frame_copy_bytes: u64,
    frame_copy_count: u64,
    total_draw_calls: u64,

    surfaces: LayerSurfaces,

    text_uploads: plan::TextUploads,
    source_text_uploads: plan::TextUploads,

    backbuffer: Option<Arc<Surface>>,

    backbuffer_gpu: Option<(u64, u64)>,

    screen_surface: Rc<RefCell<Option<surfaces::TexRef>>>,

    text: crate::core::TextComposer,

    text_gpu: Option<text_gpu::TextGpuRenderer>,

    snapshot_registry: Rc<RefCell<BTreeMap<CopyId, Rc<surfaces::TexRef>>>>,

    snapshot_registry_rev: std::cell::Cell<u64>,

    live_tex_scratch: std::collections::BTreeSet<u64>,

    last_surface_released: u64,
    warm_requests: std::vec::IntoIter<Vec<u8>>,
    warm_uploads: std::collections::VecDeque<Vec<u8>>,

    last_phases: crate::core::RenderPhases,

    force_bilinear_scale: bool,

    tuning: crate::core::RenderTuning,
}

impl WgpuRenderer {
    pub fn new(textures: TextureStore) -> Result<Self, Diag> {
        Self::new_with_options(textures, &DeviceOptions::default())
    }

    pub fn preload_assets(&mut self, keys: &[Vec<u8>]) -> (u64, u64) {
        self.textures.preload_parallel(keys);
        let mut errors = 0u64;
        for key in keys {
            if let Err(diag) = self.textures.resolve(key) {
                errors += 1;

                log::debug!(
                    target: "yu-render",
                    "[asset] preload miss key={}: {} {}",
                    String::from_utf8_lossy(key),
                    diag.code,
                    diag.detail
                );
            }
        }
        (keys.len() as u64, errors)
    }

    pub fn prefetch_assets(&mut self, keys: &[Vec<u8>]) -> u64 {
        self.textures.prefetch_request(keys)
    }

    pub fn queue_warm_uploads(&mut self, keys: Vec<Vec<u8>>) {
        self.warm_uploads.clear();
        if self.tuning.warm_upload_budget_us == 0 {
            self.warm_requests = Default::default();
            return;
        }
        self.warm_requests = keys.into_iter();
        self.refill_warm_requests();
    }

    fn refill_warm_requests(&mut self) {
        if !self.prefetch_enabled() {
            self.warm_requests = Default::default();
            return;
        }
        let count = self.warm_requests.len().min(self.textures.prefetch_slots());
        if count > 0 {
            self.textures
                .prefetch_request(&self.warm_requests.as_slice()[..count]);
            self.warm_uploads
                .extend(self.warm_requests.by_ref().take(count));
        }
    }

    fn warm_time_allowed(budget_us: u64, elapsed: std::time::Duration) -> bool {
        budget_us > 0 && elapsed.as_micros() < u128::from(budget_us)
    }

    fn warm_bytes_allowed(max_bytes: usize, bytes: usize) -> bool {
        bytes <= max_bytes
    }

    fn warm_one_texture(&mut self) {
        self.refill_warm_requests();
        let Some(key) = self.warm_uploads.pop_front() else {
            return;
        };
        if self.gpu_textures.asset_id(&key).is_some() {
            return;
        }
        if self.textures.try_promote_for_upload(&key) {
            let within_budget = self
                .textures
                .resolve_shared(&key)
                .map(|texture| {
                    Self::warm_bytes_allowed(self.tuning.warm_upload_max_bytes, texture.rgba.len())
                })
                .unwrap_or(true);
            if !within_budget {
                log::debug!(target:"yu-render", "warm upload skipped: byte budget exceeded");
                return;
            }
            if let Err(error) = self
                .gpu_textures
                .ensure_asset(&self.ctx, &mut self.textures, &key)
            {
                log::debug!(target:"yu-render", "warm upload skipped: {error}");
            }
        } else if self.textures.prefetch_pending(&key) {
            self.warm_uploads.push_back(key);
        }
    }

    pub fn prefetch_enabled(&self) -> bool {
        self.textures.prefetch_enabled()
    }

    pub fn set_defer_snapshots(&mut self, enabled: bool) {
        self.targets.set_defer_enabled(enabled);
    }

    pub fn defer_snapshots_enabled(&self) -> bool {
        self.targets.defer_enabled()
    }

    pub fn set_force_bilinear_scale(&mut self, enabled: bool) {
        self.force_bilinear_scale = enabled;
    }

    pub fn refresh_snapshot_registry(&self) {
        let rev = self.targets.snapshot_rev();
        if self.snapshot_registry_rev.get() == rev {
            return;
        }
        *self.snapshot_registry.borrow_mut() = self.targets.snapshot_refs();
        self.snapshot_registry_rev.set(rev);
    }

    pub fn snapshot_source(&self) -> Box<dyn crate::core::SnapshotSource> {
        Box::new(WgpuSnapshotSource {
            ctx: self.ctx.clone(),
            readback: readback::ReadbackCache::new(),
            registry: Rc::clone(&self.snapshot_registry),
            screen_surface: Rc::clone(&self.screen_surface),
        })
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

    fn from_context(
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
        let mut gpu_textures = TextureCache::new();
        gpu_textures.set_asset_timing(tuning.asset_timing);
        let mut targets = TargetSet::new();
        targets.set_defer_enabled(tuning.snapshot_defer);
        Ok(Self {
            ctx,
            textures,
            gpu_textures,
            pipelines,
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

    pub fn warm_text(&mut self) {
        let _ = self.text.warm();
    }

    #[must_use]
    pub fn font_summary(&self) -> Option<&str> {
        self.text.source_summary()
    }

    #[must_use]
    pub fn glyph_cache_stats(&self) -> Option<yu_font::CacheStats> {
        self.text.glyph_cache_stats()
    }

    #[must_use]
    pub fn force_font(&self) -> Option<&str> {
        self.text.force_font()
    }

    pub fn set_force_font(&mut self, family: Option<String>) {
        self.text.set_force_font(family);
    }

    pub fn context(&self) -> &GpuContext {
        &self.ctx
    }

    pub fn adapter(&self) -> &AdapterSummary {
        &self.ctx.adapter_info
    }

    pub fn gpu(&self) -> &GpuContext {
        &self.ctx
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

    pub fn textures(&self) -> &TextureStore {
        &self.textures
    }

    pub fn textures_mut(&mut self) -> &mut TextureStore {
        &mut self.textures
    }

    pub fn asset_cached(&self, key: &[u8]) -> bool {
        self.textures.cached(key)
    }

    pub fn total_draw_calls(&self) -> u64 {
        self.total_draw_calls
    }

    pub fn render_frame(&mut self, frame: &CompositorFrame) -> Result<WgpuRenderOutput, Diag> {
        self.render_inner(frame, None, false).map(|(out, _)| out)
    }

    pub fn render_frame_scaled(
        &mut self,
        frame: &CompositorFrame,
        output: Viewport,
        filter: ScaleFilter,
    ) -> Result<WgpuRenderOutput, Diag> {
        self.render_inner(frame, Some((output, filter)), false)
            .map(|(out, _)| out)
    }

    pub fn render_frame_streaming(
        &mut self,
        frame: &CompositorFrame,
    ) -> Result<StreamingFrameOutput, Diag> {
        let (out, screen) = self.render_inner(frame, None, true)?;
        let Some(screen) = screen else {
            return Err(
                Diag::fatal(device::code::TARGET, yu_log::Boundary::Platform)
                    .with_detail("a streaming frame has no screen target"),
            );
        };
        Ok(StreamingFrameOutput {
            surface: out.surface,
            report: out.report,
            stats: out.stats,
            screen_id: screen.0,
            screen_width: screen.1,
            screen_height: screen.2,
        })
    }

    #[must_use]
    pub fn screen_target(&self) -> Option<(u64, u32, u32, &wgpu::Texture)> {
        let target = self.targets.screen()?;
        Some((target.id, target.width, target.height, &target.texture))
    }

    pub fn read_snapshot(&mut self, id: CopyId) -> Option<Surface> {
        let (width, height, texture) = {
            let target = self.targets.snapshot(id)?;
            (target.width, target.height, target.texture.clone())
        };
        let encoder = self
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu read snapshot"),
            });
        let surface = self
            .snapshot_readback
            .read_now(&self.ctx, &texture, width, height, encoder)
            .ok()?;
        Some(surface)
    }

    pub fn read_screen_now(&mut self) -> Result<Surface, Diag> {
        let (width, height, texture) = {
            let target = self.targets.screen().ok_or_else(|| {
                Diag::fatal(device::code::TARGET, yu_log::Boundary::Platform)
                    .with_detail("no screen target to read")
            })?;
            (target.width, target.height, target.texture.clone())
        };
        let encoder = self
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu read screen now"),
            });
        let mut surface = self
            .readback
            .read_now(&self.ctx, &texture, width, height, encoder)?;
        force_opaque(&mut surface);
        Ok(surface)
    }

    pub fn materialized_layer_sizes(&self) -> Vec<(String, u32, u32)> {
        self.surfaces
            .materialized_layer_logical()
            .into_iter()
            .map(|(id, w, h)| (id.display(), w, h))
            .collect()
    }

    pub fn resource_snapshot(&self) -> String {
        let s = self.surfaces.stats();
        let (composites, offscreen, snapshots) = self.targets.resource_counts();
        let atlas = self
            .text_gpu
            .as_ref()
            .map_or_else(|| "-".to_string(), |text| text.atlas_stats());
        let (pf_hits, _, pf_errors, pf_bytes, pf_pending) = self.textures.prefetch_stats();
        format!(
            "created={} reused={} released={} mat={} passes={} blits={} dd={} dfr={} \
             dsw={} tel={} live={}/{}MB pooled={}/{}MB comps={} off={} snap={} \
             bg={} atlas={} pf={}h/{}e/{}MB/{}p vram={}MB",
            s.created,
            s.reused,
            s.released,
            s.materialized,
            s.surface_passes,
            s.blits,
            s.snapshot_deduped,
            s.snapshots_deferred,
            s.dead_writes,
            s.transitions_elided,
            s.live_surfaces,
            s.live_bytes / (1024 * 1024),
            s.pooled,
            s.pooled_bytes / (1024 * 1024),
            composites,
            offscreen,
            snapshots,
            self.pipelines.bind_group_count(),
            atlas,
            pf_hits,
            pf_errors,
            pf_bytes / (1024 * 1024),
            pf_pending,
            self.target_bytes() / (1024 * 1024),
        )
    }

    pub fn bind_group_count(&self) -> usize {
        self.pipelines.bind_group_count()
    }

    pub fn dump_layers(
        &mut self,
        filter: &str,
        mut emit: impl FnMut(&str, &Surface),
    ) -> Result<usize, Diag> {
        let items = self.surfaces.materialized_layers();
        let mut written = 0usize;
        for (id, tex) in items {
            let name = id.display();
            if !filter.is_empty() && !name.contains(filter) {
                continue;
            }
            let encoder = self
                .ctx
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("yu-backend-wgpu dump layer"),
                });
            let surface =
                self.readback
                    .read_now(&self.ctx, &tex.texture, tex.width, tex.height, encoder)?;
            emit(&name, &surface);
            written += 1;
        }

        let snaps: Vec<(u64, Rc<crate::wgpu::surfaces::TexRef>)> = self
            .targets
            .snapshot_refs()
            .into_iter()
            .map(|(id, tex)| (id.0, tex))
            .collect();
        for (copy_id, tex) in snaps {
            let encoder = self
                .ctx
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("yu-backend-wgpu dump snapshot"),
                });
            let surface =
                self.readback
                    .read_now(&self.ctx, &tex.texture, tex.width, tex.height, encoder)?;
            emit(&format!("snap{copy_id}"), &surface);
            written += 1;
        }
        Ok(written)
    }

    fn render_inner(
        &mut self,
        frame: &CompositorFrame,
        scale: Option<(Viewport, ScaleFilter)>,
        streaming: bool,
    ) -> Result<(WgpuRenderOutput, Option<(u64, u32, u32)>), Diag> {
        let timing = self.tuning.render_timing;
        let started = std::time::Instant::now();

        self.textures.begin_frame_for(frame);

        let evicted = self.textures.take_evicted_keys();
        if !evicted.is_empty() {
            let released = self
                .gpu_textures
                .release_evicted(&evicted, &mut self.pipelines);
            log::debug!(
                target: "yu-render",
                "[asset] gpu textures released={released} (cache evicted={})",
                evicted.len()
            );
        }
        self.frame_copy_bytes = 0;
        self.frame_copy_count = 0;
        let snapshots_before = self.targets.resource_counts().2;
        let uploads_before = self.gpu_textures.total_uploads;
        let bytes_before = self.gpu_textures.total_upload_bytes;
        let asset_before = self.gpu_textures.asset_upload_bytes;
        let asset_us_before = self.gpu_textures.asset_upload_us;

        let reads = plan::plan_reads(frame, &self.targets);
        let mut prepared = Vec::new();
        let frozen = plan::prepare_frozen(
            &self.ctx,
            frame,
            &reads,
            &mut self.textures,
            &mut self.gpu_textures,
            &mut self.pipelines,
            &mut self.targets,
            &mut self.surfaces,
            &mut prepared,
        )?;
        if !prepared.is_empty() {
            if !frozen.vertices.is_empty() {
                self.upload_vertices(bytemuck::cast_slice(&frozen.vertices))?;
            }
            let mut encoder =
                self.ctx
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("yu-backend-wgpu frozen surfaces"),
                    });
            self.encode_passes(&frozen, &mut encoder)?;
            self.ctx.queue.submit(Some(encoder.finish()));
            for (id, tex) in prepared {
                self.targets.set_snapshot(id, tex);
            }
        }
        let (plan, report, mut phases) = plan::plan(
            &self.ctx,
            frame,
            &reads,
            &mut self.textures,
            &mut self.gpu_textures,
            &mut self.pipelines,
            &mut self.targets,
            &mut self.surfaces,
            &mut self.text_uploads,
            &mut self.source_text_uploads,
            self.backbuffer.as_deref(),
            &mut self.backbuffer_gpu,
            self.screen_surface.borrow().as_ref(),
            &mut self.text,
            &mut self.text_gpu,
            self.force_bilinear_scale,
            self.tuning,
        )?;
        if (!self.warm_uploads.is_empty() || self.warm_requests.len() > 0)
            && Self::warm_time_allowed(self.tuning.warm_upload_budget_us, started.elapsed())
        {
            self.warm_one_texture();
        }
        let t_plan = started.elapsed();

        let vertex_bytes = bytemuck::cast_slice::<Vertex, u8>(&plan.vertices);
        if !plan.vertices.is_empty() {
            self.upload_vertices(vertex_bytes)?;
        }
        let mut encoder = self
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu frame"),
            });
        if let Some(text_gpu) = &self.text_gpu {
            text_gpu.encode(&plan.text_jobs, &mut encoder);
        }
        let encoded_draws = self.encode_passes(&plan, &mut encoder)?;
        let draw_calls = encoded_draws + u64::from(scale.is_some());
        self.total_draw_calls += draw_calls;

        let t_encode = started.elapsed() - t_plan;

        let surface_released = self.surfaces.stats().released;
        if !evicted.is_empty()
            || surface_released != self.last_surface_released
            || frame.frame % 60 == 0
        {
            self.last_surface_released = surface_released;
            self.live_tex_scratch.clear();
            self.surfaces.live_texture_ids(&mut self.live_tex_scratch);
            self.targets.live_texture_ids(&mut self.live_tex_scratch);
            self.gpu_textures
                .live_texture_ids(&mut self.live_tex_scratch);
            self.source_text_uploads
                .live_texture_ids(&mut self.live_tex_scratch);
            self.text_uploads
                .live_texture_ids(&mut self.live_tex_scratch);
            self.pipelines.retain_textures(&self.live_tex_scratch);
        }

        let screen_width = frame.viewport.width;
        let screen_height = frame.viewport.height;
        let needs_cpu_screen = !streaming || frame_needs_cpu_backbuffer(frame);

        if self.tuning.readback_debug {
            let group_copies: Vec<String> = frame
                .passes
                .iter()
                .flat_map(|p| p.ops.iter())
                .filter_map(|op| match op {
                    yu_gfx::Op::Copy(c) => Some(c),
                    _ => None,
                })
                .filter(|c| matches!(c.source, yu_gfx::CopySource::Group(_)))
                .map(|c| {
                    format!(
                        "copy{}snap={}",
                        c.id.0,
                        frame.screen_snapshots.contains_key(&c.id)
                    )
                })
                .collect();
            let total_copy = frame
                .passes
                .iter()
                .flat_map(|p| p.ops.iter())
                .filter(|op| matches!(op, yu_gfx::Op::Copy(_)))
                .count();
            log::warn!(
                target: "yu-kernel",
                "[rbwhy] frame={} need={} streaming={} copies={} groupsnap=[{}] snapshots={}",
                frame.frame,
                needs_cpu_screen,
                streaming,
                total_copy,
                group_copies.join(","),
                frame.screen_snapshots.len()
            );
        }

        let t_read0 = started.elapsed();
        let (screen_surface, screen_readback_bytes) = if !needs_cpu_screen {
            self.ctx.queue.submit(Some(encoder.finish()));
            let reused = match &self.backbuffer {
                Some(prev) => Arc::clone(prev),
                None => Arc::new(Surface::new(screen_width, screen_height, [0, 0, 0, 255])),
            };
            (reused, 0u64)
        } else {
            let screen = self.targets.screen().ok_or_else(|| {
                Diag::fatal(device::code::TARGET, yu_log::Boundary::Platform)
                    .with_detail("no screen target at frame end")
            })?;
            let t_inside = started.elapsed();
            let mut out = if streaming {
                self.readback.read(
                    &self.ctx,
                    &screen.texture,
                    screen_width,
                    screen_height,
                    encoder,
                )?
            } else {
                self.readback.read_now(
                    &self.ctx,
                    &screen.texture,
                    screen_width,
                    screen_height,
                    encoder,
                )?
            };

            if self.tuning.readback_debug {
                log::warn!(
                    target: "yu-kernel",
                    "[rbtime] frame={} pre={}us read={}us total={}us",
                    frame.frame,
                    (t_inside - t_read0).as_micros(),
                    (started.elapsed() - t_inside).as_micros(),
                    (started.elapsed() - t_read0).as_micros()
                );
            }
            force_opaque(&mut out);
            let bytes = out.rgba.len() as u64;
            (Arc::new(out), bytes)
        };
        self.surfaces.after_submit(&self.ctx.queue);
        // Screen COPY commands run before the next screen pass overwrites this target.
        *self.screen_surface.borrow_mut() =
            self.targets.screen().map(surfaces::TexRef::from_target);
        let t_readback = started.elapsed() - t_read0;
        phases.plan_us = t_plan.as_micros() as u64;
        phases.encode_us = t_encode.as_micros() as u64;
        if needs_cpu_screen {
            phases.readback_us = t_readback.as_micros() as u64;
        } else {
            phases.submit_us = t_readback.as_micros() as u64;
        }
        phases.asset_upload_us = self
            .gpu_textures
            .asset_upload_us
            .saturating_sub(asset_us_before);
        phases.draw_calls = draw_calls;
        phases.copy_bytes = self.frame_copy_bytes;
        phases.copy_count = self.frame_copy_count;
        phases.snapshot_alloc = self
            .targets
            .resource_counts()
            .2
            .saturating_sub(snapshots_before) as u64;
        phases.uploads = self.gpu_textures.total_uploads - uploads_before;
        phases.upload_bytes = self.gpu_textures.total_upload_bytes - bytes_before;
        phases.upload_asset_bytes = self
            .gpu_textures
            .asset_upload_bytes
            .saturating_sub(asset_before);

        let readback_bytes;
        let surface = match scale {
            Some((output, filter)) => {
                let mut encoder =
                    self.ctx
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("yu-backend-wgpu display scale"),
                        });
                self.encode_scale(filter, output, &mut encoder)?;
                let target = self.targets.scale().ok_or_else(|| {
                    Diag::fatal(device::code::TARGET, yu_log::Boundary::Platform)
                        .with_detail("missing the display scale target")
                })?;

                let scale_start = started.elapsed();
                let mut surface = self.scale_readback.read_now(
                    &self.ctx,
                    &target.texture,
                    output.width,
                    output.height,
                    encoder,
                )?;
                force_opaque(&mut surface);
                phases.readback_us += (started.elapsed() - scale_start).as_micros() as u64;
                readback_bytes = screen_readback_bytes + surface.rgba.len() as u64;
                Arc::new(surface)
            }
            None => {
                readback_bytes = screen_readback_bytes;
                Arc::clone(&screen_surface)
            }
        };
        let screen_handle = if streaming {
            self.targets
                .screen()
                .map(|target| (target.id, target.width, target.height))
        } else {
            None
        };
        self.backbuffer = Some(screen_surface);
        let total = started.elapsed();
        phases.tail_us = (total.as_micros() as u64).saturating_sub(
            phases.plan_us + phases.encode_us + phases.submit_us + phases.readback_us,
        );
        if timing {
            log::trace!(
                target: "yu-render",
                "[rt] host render_total={:.2}ms plan={:.2} encode={:.2} submit={:.2} readback={:.2} tail={:.2} uploads={} bytes={}",
                total.as_secs_f64() * 1e3,
                t_plan.as_secs_f64() * 1e3,
                t_encode.as_secs_f64() * 1e3,
                phases.submit_us as f64 / 1000.0,
                phases.readback_us as f64 / 1000.0,
                phases.tail_us as f64 / 1000.0,
                phases.uploads,
                phases.upload_bytes,
            );
        }
        phases.readback_bytes = readback_bytes;
        self.last_phases = phases;
        let stats = GpuStats {
            adapter: self.ctx.adapter_info.clone(),
            draw_calls,
            texture_uploads: self.gpu_textures.total_uploads - uploads_before,
            upload_bytes: self.gpu_textures.total_upload_bytes - bytes_before,
            total_texture_uploads: self.gpu_textures.total_uploads,
            total_upload_bytes: self.gpu_textures.total_upload_bytes,
            pipelines_created: self.pipelines.total_pipelines_created,
            bind_groups_created: self.pipelines.total_bind_groups_created,
            pipelines: self.pipelines.pipelines(),
            bind_groups: self.pipelines.bind_groups(),
            cached_textures: self.gpu_textures.cached_textures(),
            offscreen_targets: self.targets.offscreen_count(),
            layer_composites: self.surfaces.stats().surface_passes as usize,
            vertex_bytes: vertex_bytes.len() as u64,
            readback_bytes,
        };

        Ok((
            WgpuRenderOutput {
                surface,
                report,
                stats,
            },
            screen_handle,
        ))
    }

    fn upload_vertices(&mut self, bytes: &[u8]) -> Result<(), Diag> {
        let needed = bytes.len() as u64;
        let recreate = self
            .vertex_buffer
            .as_ref()
            .is_none_or(|slot| slot.capacity < needed);
        if recreate {
            let capacity = needed.next_power_of_two().max(64 * 1024);
            let buffer = self
                .ctx
                .checked_oom(&format!("vertex buffer {capacity}B"), || {
                    self.ctx.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("yu-backend-wgpu vertices"),
                        size: capacity,
                        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    })
                })?;
            self.vertex_buffer = Some(VertexBufferSlot { buffer, capacity });
        }
        let slot = self
            .vertex_buffer
            .as_ref()
            .expect("vertex buffer created above");
        self.ctx.queue.write_buffer(&slot.buffer, 0, bytes);
        Ok(())
    }

    fn encode_passes(
        &mut self,
        plan: &passes::FramePlan,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<u64, Diag> {
        let mut draw_calls = 0u64;
        let pipelines = &self.pipelines;
        let targets = &self.targets;
        let gpu = &self.gpu_textures;
        let vertex_buffer = self.vertex_buffer.as_ref().map(|slot| &slot.buffer);
        let resolve_view = |id: u64| -> Option<&wgpu::TextureView> {
            plan.views
                .get(&id)
                .or_else(|| gpu.get(id).map(|texture| &texture.view))
                .or_else(|| targets.view_by_id(id))
        };
        let resolve_texture = |id: u64| -> Option<&wgpu::Texture> {
            plan.textures
                .get(&id)
                .or_else(|| gpu.get(id).map(|texture| &texture.texture))
                .or_else(|| targets.texture_by_id(id))
        };
        for pass in &plan.passes {
            for id in &pass.clear_targets {
                let Some(view) = resolve_view(*id) else {
                    return Err(
                        Diag::fatal(device::code::TARGET, yu_log::Boundary::Platform)
                            .with_detail(format!("clear target {id} missing")),
                    );
                };
                let attachments = [Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })];
                let _ = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    multiview_mask: None,
                    label: Some("yu-backend-wgpu clear"),
                    color_attachments: &attachments,
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
            }

            for (id, color) in &pass.clear_colors {
                let Some(view) = resolve_view(*id) else {
                    return Err(
                        Diag::fatal(device::code::TARGET, yu_log::Boundary::Platform)
                            .with_detail(format!("solid clear target {id} missing")),
                    );
                };
                let attachments = [Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: f64::from(color[0]),
                            g: f64::from(color[1]),
                            b: f64::from(color[2]),
                            a: f64::from(color[3]),
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })];
                let _ = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    multiview_mask: None,
                    label: Some("yu-backend-wgpu clear color"),
                    color_attachments: &attachments,
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
            }
            let Some(planned_target) = pass.target.as_ref() else {
                continue;
            };
            if matches!(planned_target, PlannedTarget::Commands) {
                for blit in &pass.blits {
                    let source = resolve_texture(blit.source_id).ok_or_else(|| {
                        Diag::fatal(device::code::TARGET, yu_log::Boundary::Platform).with_detail(
                            format!(
                                "blit({}) source texture {} missing",
                                blit.label, blit.source_id
                            ),
                        )
                    })?;
                    let dest = resolve_texture(blit.dest_id).ok_or_else(|| {
                        Diag::fatal(device::code::TARGET, yu_log::Boundary::Platform).with_detail(
                            format!(
                                "blit({}) target texture {} missing",
                                blit.label, blit.dest_id
                            ),
                        )
                    })?;
                    encoder.copy_texture_to_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: source,
                            mip_level: 0,
                            origin: wgpu::Origin3d {
                                x: blit.src_origin.0,
                                y: blit.src_origin.1,
                                z: 0,
                            },
                            aspect: wgpu::TextureAspect::All,
                        },
                        wgpu::TexelCopyTextureInfo {
                            texture: dest,
                            mip_level: 0,
                            origin: wgpu::Origin3d {
                                x: blit.dst_origin.0,
                                y: blit.dst_origin.1,
                                z: 0,
                            },
                            aspect: wgpu::TextureAspect::All,
                        },
                        wgpu::Extent3d {
                            width: blit.width,
                            height: blit.height,
                            depth_or_array_layers: 1,
                        },
                    );
                    self.frame_copy_bytes = self.frame_copy_bytes.saturating_add(
                        u64::from(blit.width)
                            .saturating_mul(u64::from(blit.height))
                            .saturating_mul(8),
                    );
                    self.frame_copy_count += 1;
                }

                for paint in &pass.paints {
                    let Some(view) = resolve_view(paint.target_id) else {
                        return Err(
                            Diag::fatal(device::code::TARGET, yu_log::Boundary::Platform)
                                .with_detail(format!("fill target {} missing", paint.target_id)),
                        );
                    };
                    let pipeline = pipelines.paint_pipeline(paint.alpha_only).ok_or_else(|| {
                        Diag::fatal(device::code::TARGET, yu_log::Boundary::Platform)
                            .with_detail("fill pipeline missing")
                    })?;
                    let bind = pipelines
                        .paint_bind_group(paint.alpha_only, paint.color)
                        .ok_or_else(|| {
                            Diag::fatal(device::code::TARGET, yu_log::Boundary::Platform)
                                .with_detail("fill bind group missing")
                        })?;
                    let attachments = [Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })];
                    let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        multiview_mask: None,
                        label: Some("yu-backend-wgpu surface paint"),
                        color_attachments: &attachments,
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    if let Some(buffer) = vertex_buffer {
                        render_pass.set_vertex_buffer(0, buffer.slice(..));
                    }
                    render_pass.set_pipeline(pipeline);
                    render_pass.set_bind_group(0, bind, &[]);
                    render_pass.draw(paint.first_vertex..paint.first_vertex + 6, 0..1);
                }
                continue;
            }
            let target_view: &wgpu::TextureView = match planned_target {
                PlannedTarget::Screen => {
                    targets.screen().map(|target| &target.view).ok_or_else(|| {
                        Diag::fatal(device::code::TARGET, yu_log::Boundary::Platform)
                            .with_detail("missing the screen target")
                    })?
                }
                PlannedTarget::Offscreen(id) => targets
                    .offscreen(id)
                    .map(|target| &target.view)
                    .ok_or_else(|| {
                        Diag::fatal(device::code::TARGET, yu_log::Boundary::Platform)
                            .with_detail(format!("missing offscreen target {}", id.display()))
                    })?,
                PlannedTarget::Surface(id) => resolve_view(*id).ok_or_else(|| {
                    Diag::fatal(device::code::TARGET, yu_log::Boundary::Platform)
                        .with_detail(format!("missing layer surface {id}"))
                })?,
                PlannedTarget::Commands => unreachable!("handled above"),
            };
            let load = if pass.load {
                wgpu::LoadOp::Load
            } else {
                wgpu::LoadOp::Clear(pass.clear)
            };
            let attachments = [Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })];
            let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                multiview_mask: None,
                label: Some("yu-backend-wgpu pass"),
                color_attachments: &attachments,
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            if let Some(buffer) = vertex_buffer {
                if !pass.draws.is_empty() {
                    render_pass.set_vertex_buffer(0, buffer.slice(..));
                }
            }
            let mut current_pipeline: Option<(BlendMode, u8)> = None;
            let mut current_bind = None;
            let mut index = 0usize;
            while index < pass.draws.len() {
                let draw = &pass.draws[index];
                let (pipeline, pipe_kind) = match &draw.kind {
                    passes::DrawKind::Quad => (pipelines.pipeline(draw.blend, false), 0u8),
                    passes::DrawKind::QuadPixel => (pipelines.normal_pixel_pipeline(), 1u8),
                    passes::DrawKind::GroupQuad => (pipelines.pipeline(draw.blend, true), 4u8),
                    passes::DrawKind::TransitionPsc { .. } => {
                        (pipelines.psc_pipeline(draw.blend), 2)
                    }
                    passes::DrawKind::TransitionMaskNormal { pass, .. } => (
                        pipelines.transition_mask_normal_pipeline(*pass),
                        12 + *pass as u8,
                    ),
                    passes::DrawKind::TransitionPsd { .. } => {
                        (pipelines.psd_pipeline(draw.blend), 3)
                    }
                    passes::DrawKind::Aux { pipeline, .. } => match pipeline {
                        passes::AuxPipeline::LayerMerge => (pipelines.layer_merge_pipeline(), 10),
                        passes::AuxPipeline::Composite => (pipelines.composite_pipeline(), 6),
                        passes::AuxPipeline::Lerp => (pipelines.lerp_pipeline(), 7),
                        passes::AuxPipeline::Transition => {
                            (pipelines.anchor_transition_pipeline(), 11)
                        }
                        passes::AuxPipeline::Transform => (pipelines.transform_pipeline(), 8),
                        passes::AuxPipeline::Resample => (pipelines.resample_pipeline(), 9),
                    },
                };
                let pipeline = pipeline.ok_or_else(|| {
                    Diag::fatal(device::code::TARGET, yu_log::Boundary::Platform).with_detail(
                        format!(
                            "missing the {} pipeline for blend {}",
                            draw.blend.name(),
                            if pipe_kind == 0 { "" } else { "surface write" }
                        ),
                    )
                })?;
                let key = (draw.blend, pipe_kind);
                if current_pipeline != Some(key) {
                    render_pass.set_pipeline(pipeline);
                    current_pipeline = Some(key);
                }
                let bind = match &draw.kind {
                    passes::DrawKind::TransitionPsc { bind_index }
                    | passes::DrawKind::TransitionMaskNormal { bind_index, .. }
                    | passes::DrawKind::TransitionPsd { bind_index } => {
                        &plan.transition_bind_groups[*bind_index as usize]
                    }
                    passes::DrawKind::Aux { bind_index, .. } => {
                        &plan.aux_bind_groups[*bind_index as usize]
                    }
                    passes::DrawKind::Quad
                    | passes::DrawKind::QuadPixel
                    | passes::DrawKind::GroupQuad => pipelines
                        .bind_group(draw.texture_id, draw.filter)
                        .ok_or_else(|| {
                            Diag::fatal(device::code::TARGET, yu_log::Boundary::Platform)
                                .with_detail(format!(
                                    "missing the bind group for texture {} / {:?}",
                                    draw.texture_id, draw.filter
                                ))
                        })?,
                };
                let bind_key = match &draw.kind {
                    passes::DrawKind::TransitionPsc { bind_index }
                    | passes::DrawKind::TransitionMaskNormal { bind_index, .. }
                    | passes::DrawKind::TransitionPsd { bind_index } => {
                        (u64::MAX - u64::from(*bind_index), draw.filter)
                    }
                    passes::DrawKind::Aux { bind_index, .. } => {
                        (u64::MAX / 2 - u64::from(*bind_index), draw.filter)
                    }
                    passes::DrawKind::Quad
                    | passes::DrawKind::QuadPixel
                    | passes::DrawKind::GroupQuad => (draw.texture_id, draw.filter),
                };
                if current_bind != Some(bind_key) {
                    render_pass.set_bind_group(0, bind, &[]);
                    current_bind = Some(bind_key);
                }

                if matches!(draw.kind, passes::DrawKind::Aux { .. }) {
                    render_pass.draw(0..3, 0..1);
                    draw_calls += 1;
                    index += 1;
                } else if matches!(
                    draw.kind,
                    passes::DrawKind::Quad | passes::DrawKind::GroupQuad
                ) {
                    let mut end = index + 1;
                    while end < pass.draws.len() {
                        let next = &pass.draws[end];
                        let same_kind = matches!(
                            (&draw.kind, &next.kind),
                            (passes::DrawKind::Quad, passes::DrawKind::Quad)
                                | (passes::DrawKind::GroupQuad, passes::DrawKind::GroupQuad)
                        );
                        if same_kind
                            && next.blend == draw.blend
                            && next.texture_id == draw.texture_id
                            && next.filter == draw.filter
                        {
                            end += 1;
                        } else {
                            break;
                        }
                    }
                    let first = pass.first_vertex + (index as u32) * 6;
                    let count = ((end - index) as u32) * 6;
                    render_pass.draw(first..first + count, 0..1);
                    draw_calls += 1;
                    index = end;
                } else {
                    let first = pass.first_vertex + (index as u32) * 6;
                    render_pass.draw(first..first + 6, 0..1);
                    draw_calls += 1;
                    index += 1;
                }
            }
        }
        Ok(draw_calls)
    }

    fn encode_scale(
        &mut self,
        filter: ScaleFilter,
        output: Viewport,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<(), Diag> {
        let screen = self.targets.screen().ok_or_else(|| {
            Diag::fatal(device::code::TARGET, yu_log::Boundary::Platform)
                .with_detail("display scale missing the screen source texture")
        })?;
        let source_id = screen.id;
        let source_width = screen.width;
        let source_height = screen.height;
        let source_view = screen.view.clone();

        self.pipelines.ensure_scale_pipeline(&self.ctx, filter)?;

        let param = match filter {
            ScaleFilter::Sharp => [1.25, 1.25],
            ScaleFilter::Bicubic => [2.0 / source_width as f32, 0.0],
        };
        self.pipelines.ensure_scale_bind_group(
            &self.ctx,
            source_id,
            &source_view,
            filter,
            [source_width as f32, source_height as f32],
            param,
        )?;
        self.targets
            .ensure_scale(&self.ctx, output.width, output.height, &mut self.pipelines)?;

        let pipeline = self.pipelines.scale_pipeline(filter).ok_or_else(|| {
            Diag::fatal(device::code::TARGET, yu_log::Boundary::Platform)
                .with_detail("missing the display scale pipeline")
        })?;
        let bind = self
            .pipelines
            .scale_bind_group(
                source_id,
                filter,
                [source_width as f32, source_height as f32],
                param,
            )
            .ok_or_else(|| {
                Diag::fatal(device::code::TARGET, yu_log::Boundary::Platform)
                    .with_detail("missing the display scale bind group")
            })?;
        let target = self.targets.scale().ok_or_else(|| {
            Diag::fatal(device::code::TARGET, yu_log::Boundary::Platform)
                .with_detail("missing the display scale target")
        })?;

        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: &target.view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })];
        let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            multiview_mask: None,
            label: Some("yu-backend-wgpu display scale"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        render_pass.set_pipeline(pipeline);
        render_pass.set_bind_group(0, bind, &[]);
        render_pass.draw(0..6, 0..1);
        Ok(())
    }
}

fn frame_needs_cpu_backbuffer(frame: &yu_gfx::CompositorFrame) -> bool {
    for pass in &frame.passes {
        for op in &pass.ops {
            let yu_gfx::Op::Copy(copy) = op else {
                continue;
            };
            if !matches!(copy.source, yu_gfx::CopySource::Group(_)) {
                continue;
            }
            if !frame.screen_snapshots.contains_key(&copy.id) {
                return true;
            }
        }
    }
    false
}

fn force_opaque(surface: &mut Surface) {
    let rgba = &mut surface.rgba;
    let mut chunks = rgba.chunks_exact_mut(64);
    for px in &mut chunks {
        px[3] = 255;
        px[7] = 255;
        px[11] = 255;
        px[15] = 255;
        px[19] = 255;
        px[23] = 255;
        px[27] = 255;
        px[31] = 255;
        px[35] = 255;
        px[39] = 255;
        px[43] = 255;
        px[47] = 255;
        px[51] = 255;
        px[55] = 255;
        px[59] = 255;
        px[63] = 255;
    }
    for px in chunks.into_remainder().chunks_exact_mut(4) {
        px[3] = 255;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use yu_gfx::{
        Clear, CopyKind, CopyOp, CopyRegion, CopySource, CopyTiming, LayerId, Op, OpStatus, Pass,
        PassTarget, ScreenSnapshot, TextureRef,
    };
    use yu_vfs::{Codec, MemSource};

    #[test]
    fn warm_budget_covers_off_default_saturation_and_overflow() {
        use std::time::Duration;
        assert!(!WgpuRenderer::warm_time_allowed(0, Duration::ZERO));
        assert!(WgpuRenderer::warm_time_allowed(
            2_000,
            Duration::from_micros(1_999)
        ));
        assert!(!WgpuRenderer::warm_time_allowed(
            2_000,
            Duration::from_micros(2_000)
        ));
        assert!(!WgpuRenderer::warm_time_allowed(
            2_000,
            Duration::from_micros(2_001)
        ));
        assert!(WgpuRenderer::warm_bytes_allowed(usize::MAX, 4));
        assert!(WgpuRenderer::warm_bytes_allowed(4, 4));
        assert!(!WgpuRenderer::warm_bytes_allowed(4, 5));
        assert!(!WgpuRenderer::warm_bytes_allowed(0, 1));
    }

    #[test]
    fn warm_upload_off_and_oversize_skip_real_requests() {
        let mut renderer = test_renderer();
        renderer.textures.set_prefetch_enabled(true);
        renderer.tuning.warm_upload_budget_us = 0;
        renderer.queue_warm_uploads(vec![b"asset".to_vec()]);
        assert!(renderer.warm_uploads.is_empty());
        assert_eq!(renderer.warm_requests.len(), 0);

        renderer.textures.insert_rgba(b"asset", 2, 2, vec![0; 16]);
        renderer.tuning.warm_upload_budget_us = 2_000;
        renderer.tuning.warm_upload_max_bytes = 4;
        renderer.queue_warm_uploads(vec![b"asset".to_vec()]);
        renderer.warm_one_texture();
        assert!(renderer.warm_uploads.is_empty());
        assert!(renderer.gpu_textures.asset_id(b"asset").is_none());
    }

    fn test_renderer() -> WgpuRenderer {
        let textures = TextureStore::new(
            Box::new(MemSource::new(Codec::Cp932)),
            Codec::Cp932,
            Vec::new(),
        );
        WgpuRenderer::new(textures).unwrap()
    }

    fn copy(id: u64) -> Pass {
        let dest = LayerId::new(format!("copy-{id}"));
        Pass {
            target: PassTarget::Texture(dest.clone()),
            clear: None,
            ops: vec![Op::Copy(CopyOp {
                seq: id,
                id: CopyId(id),
                kind: CopyKind::Copy2,
                source: CopySource::Screen(LayerId::new("screen")),
                source_texture: None,
                dest_texture_before: None,
                blank_if_source_missing: false,
                texts: Vec::new(),
                dest,
                region: CopyRegion::Full,
                timing: CopyTiming::CommandCurrent,
                status: OpStatus::Executable,
            })],
        }
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn copy_keeps_group_pixels_after_group_is_redrawn() {
        let mut renderer = test_renderer();
        let mut frame = CompositorFrame::new(1, Viewport::new(4, 2));
        let group = LayerId::new("group");
        let red = [255, 0, 0, 255];
        let blue = [0, 0, 255, 255];
        let mut pass = copy(1);
        let Op::Copy(op) = &mut pass.ops[0] else {
            unreachable!()
        };
        op.source = CopySource::Group(group.clone());
        frame.passes = vec![
            Pass {
                target: PassTarget::Offscreen(group),
                clear: Some(Clear::explicit(red)),
                ops: vec![],
            },
            pass,
        ];
        renderer.render_frame_streaming(&frame).unwrap();
        assert_eq!(
            renderer.read_snapshot(CopyId(1)).unwrap().rgba,
            red.repeat(8)
        );
        frame.frame += 1;
        frame.passes[0].clear = Some(Clear::explicit(blue));
        renderer.render_frame_streaming(&frame).unwrap();
        assert_eq!(
            renderer.read_snapshot(CopyId(1)).unwrap().rgba,
            red.repeat(8)
        );
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn copy_keeps_deferred_crop_after_same_size_asset_update() {
        let mut renderer = test_renderer();
        renderer.set_defer_snapshots(true);
        let mut frame = CompositorFrame::new(1, Viewport::new(4, 2));
        let key = b"live";
        let red = [255, 0, 0, 255];
        let blue = [0, 0, 255, 255];
        let mut pass = copy(1);
        let Op::Copy(op) = &mut pass.ops[0] else {
            unreachable!()
        };
        op.source = CopySource::Layer(LayerId::new("source"));
        op.source_texture = Some(TextureRef::Asset(key.to_vec()));
        let mut full = pass.clone();
        let Op::Copy(op) = &mut full.ops[0] else {
            unreachable!()
        };
        op.id = CopyId(2);
        op.seq = 2;
        op.dest = LayerId::new("live-dest");
        full.target = PassTarget::Texture(op.dest.clone());
        let Op::Copy(op) = &mut pass.ops[0] else {
            unreachable!()
        };
        op.region = CopyRegion::Partial {
            x: Some(1),
            y: Some(0),
            x2: Some(2),
            y2: Some(0),
        };
        frame.passes.push(pass);
        renderer
            .textures_mut()
            .insert_rgba(key, 4, 2, red.repeat(8));
        renderer.render_frame_streaming(&frame).unwrap();
        assert!(renderer.read_snapshot(CopyId(1)).is_none());
        frame.frame += 1;
        frame.passes.push(full);
        renderer
            .textures_mut()
            .insert_rgba(key, 4, 2, blue.repeat(8));
        renderer.render_frame_streaming(&frame).unwrap();
        assert_eq!(
            renderer.read_snapshot(CopyId(2)).unwrap().rgba,
            blue.repeat(8)
        );
        frame.frame += 1;
        frame.text_revisions.insert(LayerId::new("copy-1"), 1);
        renderer.render_frame_streaming(&frame).unwrap();
        assert_eq!(
            renderer.read_snapshot(CopyId(1)).unwrap().rgba,
            red.repeat(2)
        );
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn copy_keeps_pixels_after_same_size_asset_update() {
        let mut renderer = test_renderer();
        let mut frame = CompositorFrame::new(1, Viewport::new(4, 2));
        let key = b"live";
        let red = [255, 0, 0, 255];
        let blue = [0, 0, 255, 255];
        let asset_copy = |id| {
            let mut pass = copy(id);
            let Op::Copy(op) = &mut pass.ops[0] else {
                unreachable!()
            };
            op.source = CopySource::Layer(LayerId::new("source"));
            op.source_texture = Some(TextureRef::Asset(key.to_vec()));
            pass
        };
        renderer
            .textures_mut()
            .insert_rgba(key, 4, 2, red.repeat(8));
        frame.passes.push(asset_copy(1));
        renderer.render_frame_streaming(&frame).unwrap();
        assert_eq!(
            renderer.read_snapshot(CopyId(1)).unwrap().rgba,
            red.repeat(8)
        );
        frame.frame += 1;
        renderer
            .textures_mut()
            .insert_rgba(key, 4, 2, blue.repeat(8));
        frame.passes.push(asset_copy(2));
        renderer.render_frame_streaming(&frame).unwrap();
        assert_eq!(
            renderer.read_snapshot(CopyId(2)).unwrap().rgba,
            blue.repeat(8)
        );
        assert_eq!(
            renderer.read_snapshot(CopyId(1)).unwrap().rgba,
            red.repeat(8)
        );
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn warm_uploads_refill_after_worker_queue_saturates() {
        use image::ImageEncoder;
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&[1, 2, 3, 255], 1, 1, image::ExtendedColorType::Rgba8)
            .unwrap();
        let mut source = MemSource::new(Codec::Cp932);
        let keys: Vec<_> = (0..45).map(|i| format!("ui/{i}").into_bytes()).collect();
        for key in &keys {
            source
                .insert(&[key.as_slice(), b".png"].concat(), png.clone())
                .unwrap();
        }
        let mut textures = TextureStore::new(
            Box::new(source),
            Codec::Cp932,
            vec![yu_gfx::ImageFormat::Png],
        );
        textures.set_prefetch_enabled(true);
        let mut renderer = WgpuRenderer::new(textures).unwrap();
        renderer.queue_warm_uploads(keys.clone());
        let mut frame = CompositorFrame::new(0, Viewport::new(4, 1));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !renderer.warm_uploads.is_empty() && std::time::Instant::now() < deadline {
            frame.frame += 1;
            renderer.render_frame_streaming(&frame).unwrap();
            assert!(renderer.render_phases().uploads <= 1);
        }
        assert_eq!(
            keys.iter()
                .filter(|k| renderer.gpu_textures.asset_id(k).is_some())
                .count(),
            keys.len()
        );
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn recycled_copy_clears_uncovered_pixels() {
        let mut renderer = test_renderer();
        renderer.set_defer_snapshots(false);
        let mut frame = CompositorFrame::new(0, Viewport::new(4, 1));
        frame.clear = Clear::explicit([255, 0, 0, 255]);
        renderer.render_frame_streaming(&frame).unwrap();
        frame.frame = 1;
        frame.passes.push(copy(1));
        renderer.render_frame_streaming(&frame).unwrap();
        assert_eq!(
            renderer.read_snapshot(CopyId(1)).unwrap().rgba,
            [255, 0, 0, 255].repeat(4)
        );
        renderer.refresh_snapshot_registry();
        frame.frame = 2;
        frame.clear = Clear::explicit([0, 255, 255, 255]);
        frame.passes.clear();
        renderer.render_frame(&frame).unwrap();
        let held = renderer.surface_stats();
        assert_eq!((held.pending, held.pooled), (0, 0));
        assert_eq!(renderer.texture_inventory().registered_versions, 1);
        renderer.refresh_snapshot_registry();
        frame.frame = 3;
        renderer.render_frame_streaming(&frame).unwrap();
        let retired = renderer.surface_stats();
        assert_eq!((retired.pending, retired.pooled), (1, 0));
        assert!(retired.retirement_submitted > 0);
        renderer
            .context()
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        frame.frame = 4;
        let mut crop = copy(2);
        let Op::Copy(op) = &mut crop.ops[0] else {
            unreachable!()
        };
        op.region = CopyRegion::Partial {
            x: Some(2),
            y: Some(0),
            x2: Some(5),
            y2: Some(0),
        };
        frame.passes.push(crop);
        renderer.render_frame(&frame).unwrap();
        let recycled = renderer.surface_stats();
        assert_eq!(recycled.last_recycled, retired.retirement_submitted);
        assert!(recycled.retirement_completed >= recycled.last_recycled);
        assert_eq!(recycled.reused, 1);
        assert_eq!(recycled.created, 0);
        let mut expected = [0, 255, 255, 255].repeat(2);
        expected.resize(16, 0);
        assert_eq!(renderer.read_snapshot(CopyId(2)).unwrap().rgba, expected);
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn deferred_crops_share_only_identical_pixels() {
        let mut renderer = test_renderer();
        renderer.set_defer_snapshots(true);
        let mut frame = CompositorFrame::new(0, Viewport::new(4, 1));
        frame.clear = Clear::explicit([255, 0, 0, 255]);
        renderer.render_frame_streaming(&frame).unwrap();
        frame.frame = 1;
        frame.passes.push(copy(1));
        for id in 2..=5 {
            let mut pass = copy(id);
            let Op::Copy(op) = &mut pass.ops[0] else {
                unreachable!()
            };
            op.source = CopySource::Layer(LayerId::new(format!("alias-{id}")));
            op.source_texture = Some(TextureRef::Snapshot(CopyId(1)));
            op.region = CopyRegion::Partial {
                x: Some(0),
                y: Some(0),
                x2: Some(if id == 5 { 1 } else { 0 }),
                y2: Some(0),
            };
            frame.passes.push(pass);
        }
        renderer.render_frame_streaming(&frame).unwrap();
        assert_eq!(renderer.targets.deferred_ids().len(), 4);
        frame.frame = 2;
        for id in 2..=5 {
            frame
                .text_revisions
                .insert(LayerId::new(format!("copy-{id}")), 1);
        }
        renderer.render_frame_streaming(&frame).unwrap();
        for id in 2..=5 {
            let crop = renderer.read_snapshot(CopyId(id)).unwrap();
            let expected = [255, 0, 0, 255].repeat(if id == 5 { 2 } else { 1 });
            assert_eq!(crop.rgba, expected);
        }
        assert_eq!(renderer.render_phases().copy_count, 2);
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn screen_copies_freeze_before_redraw_and_resize() {
        let mut renderer = test_renderer();
        let mut reader = renderer.snapshot_source();
        let mut frame = CompositorFrame::new(0, Viewport::new(8, 4));
        let red = [255, 0, 0, 255];
        let blue = [0, 0, 255, 255];
        frame.clear = Clear::explicit(red);
        let first = renderer.render_frame_streaming(&frame).unwrap();
        assert_eq!(reader.read_screen().unwrap().rgba, red.repeat(32));
        frame.frame = 1;
        frame.clear = Clear::explicit(blue);
        frame.passes = vec![copy(1), copy(2)];
        frame.screen_snapshots.insert(
            CopyId(2),
            Arc::new(ScreenSnapshot {
                layers: Vec::new(),
                passes: vec![Pass {
                    target: PassTarget::Screen,
                    ops: Vec::new(),
                    clear: Some(frame.clear),
                }],
                text_draws: Default::default(),
                text_revisions: Default::default(),
                text_layout: None,
                snapshot_textures: Default::default(),
                layer_ids: Default::default(),
                contract_key: 1,
                frame: 1,
            }),
        );
        let second = renderer.render_frame_streaming(&frame).unwrap();
        assert_eq!(first.screen_id, second.screen_id);
        assert_eq!(
            renderer.read_snapshot(CopyId(1)).unwrap().rgba,
            red.repeat(32)
        );
        assert_eq!(
            renderer.read_snapshot(CopyId(2)).unwrap().rgba,
            blue.repeat(32)
        );
        assert_eq!(reader.read_screen().unwrap().rgba, blue.repeat(32));
        let copies = renderer.render_phases().copy_count;
        frame.frame = 2;
        frame.viewport = Viewport::new(4, 2);
        frame.clear = Clear::explicit(red);
        frame.passes.push(copy(3));
        let mut cropped = copy(4);
        let Op::Copy(op) = &mut cropped.ops[0] else {
            unreachable!()
        };
        op.region = CopyRegion::Partial {
            x: Some(1),
            y: Some(0),
            x2: Some(2),
            y2: Some(0),
        };
        frame.passes.push(cropped);
        frame
            .screen_snapshots
            .insert(CopyId(4), frame.screen_snapshots[&CopyId(2)].clone());
        renderer.render_frame_streaming(&frame).unwrap();
        assert_eq!(
            renderer.read_snapshot(CopyId(2)).unwrap().rgba,
            blue.repeat(32)
        );
        assert_eq!(
            renderer.read_snapshot(CopyId(3)).unwrap().rgba,
            blue.repeat(32)
        );
        let crop = renderer.read_snapshot(CopyId(4)).unwrap();
        assert_eq!((crop.width, crop.height), (2, 1));
        assert_eq!(crop.rgba, red.repeat(2));
        assert_eq!(reader.read_screen().unwrap().rgba, red.repeat(8));
        renderer.reset();
        assert!(reader.read_screen().is_none());
        assert_eq!(copies, 1);
    }

    #[test]
    fn vertex_layout_is_tightly_packed() {
        assert_eq!(Vertex::SIZE, 20);
        let vertex = Vertex {
            position: [1.0, 2.0],
            uv: [3.0, 4.0],
            alpha: 5.0,
        };
        let bytes = bytemuck::bytes_of(&vertex);
        assert_eq!(bytes.len(), 20);
        assert_eq!(f32::from_ne_bytes(bytes[0..4].try_into().unwrap()), 1.0);
        assert_eq!(f32::from_ne_bytes(bytes[16..20].try_into().unwrap()), 5.0);
    }
}
