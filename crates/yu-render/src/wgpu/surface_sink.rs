mod text;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::rc::Weak;

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_gfx::FrozenAsset;
use yu_gfx::FrozenSurface;
use yu_gfx::LayerId;
use yu_gfx::SurfaceCommand;
use yu_gfx::WeakStorageHandle;
use yu_gfx::surface::Paint;
use yu_gfx::surface::Texture;
use yu_gfx::surface::cgact_filter::CgactBlurKind;
use yu_gfx::surface::cgact_filter::CgactFilterOp;
use yu_gfx::surface::command::SurfaceOp;
use yu_gfx::surface::composite::GpuCompositePlan;
use yu_gfx::surface::session::GpuSurface;
use yu_gfx::surface::session::SurfaceInput;
use yu_gfx::surface::session::SurfaceOutcome;
use yu_gfx::surface::session::SurfaceSink;
use yu_gfx::surface::version::gpu_surface_with_region;
use yu_shader::plan::Program;

use crate::wgpu::device::GpuContext;
use crate::wgpu::exact_compose::ExactCarry;
use crate::wgpu::exact_compose::ExactComposer;
use crate::wgpu::exact_compose::ExactDrawCall;
use crate::wgpu::exact_compose::ExactGpuParams;
use crate::wgpu::exact_compose::exact_gpu_params;
use crate::wgpu::frame::passes::BlitCmd;
use crate::wgpu::frame::passes::ExactDrawParams;
use crate::wgpu::frame::passes::FramePlan;
use crate::wgpu::frame::passes::PaintCmd;
use crate::wgpu::frame::passes::PlannedPass;
use crate::wgpu::frame::passes::PlannedTarget;
use crate::wgpu::frame::passes::QuadRectU32;
use crate::wgpu::frame::passes::push_quad;
use crate::wgpu::pipelines::AnchorTransitionBindParams;
use crate::wgpu::pipelines::CompositeBindParams;
use crate::wgpu::pipelines::LayerMergeBindParams;
use crate::wgpu::pipelines::LerpBindParams;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::pipelines::RenderKey;
use crate::wgpu::pipelines::ResampleBindGroupRequest;
use crate::wgpu::readback::ReadbackCache;
use crate::wgpu::render::encode::CommandPassEncodeCtx;
use crate::wgpu::render::encode::encode_command_pass;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SurfaceSinkStats {
    pub executed: u64,

    pub composites: u64,

    pub flushes: u64,

    pub submits: u64,

    pub readpoint_submits: u64,

    pub readbacks: u64,

    pub readback_failures: u64,

    pub upload_bytes: u64,

    pub readback_bytes: u64,

    pub readback_us: u64,

    pub readback_p50_us: u64,

    pub readback_p95_us: u64,

    pub readback_p99_us: u64,

    pub retired: u64,

    pub resident_bytes: usize,

    pub input_bytes: usize,

    pub text_deferred: u64,

    pub text_materialized: u64,

    pub peak_live_textures: usize,

    pub cpu_fallbacks: u64,

    pub cpu_fallbacks_by: [u64; 5],

    pub budget_refusals: u64,

    pub pool_created: u64,

    pub pool_reused: u64,

    pub resample_map_bytes: usize,
}

const VERTEX_IDLE_FLUSHES: u32 = 16;

const VERTEX_IDLE_CAPACITY: u64 = 64 * 1024;

struct VertexSlot {
    buffer: wgpu::Buffer,

    capacity: u64,

    cursor: u64,
}

fn shared_composite_crop(
    shared: &mut SinkShared,
    spec: &GpuCompositePlan,
    region: yu_gfx::CopyRegion,
    display: yu_gfx::SizeU32,
) -> SurfaceOutcome {
    let composed = match shared.compose(spec) {
        Ok(texture) => texture,
        Err(diag) => {
            log::warn!(target: "yu-render", "[surface-sink] composite falls back to the cpu kernel: {diag}");
            return SurfaceOutcome::Cpu;
        }
    };
    let composed = shared.stage_composed(composed, spec.size);
    match shared.copy_crop(&composed, None, region, display) {
        Ok(outcome) => SurfaceOutcome::Gpu(outcome),
        Err(diag) => {
            log::warn!(target: "yu-render", "[surface-sink] composite crop falls back to the cpu kernel: {diag}");
            SurfaceOutcome::Cpu
        }
    }
}

struct FrameDrawCall<'a> {
    layer: &'a yu_gfx::Layer,
    src: Rc<TexRef>,
    size: (u32, u32),
    filter: crate::wgpu::pipelines::FilterKind,
    mask: Option<(Rc<TexRef>, i32)>,
    t: i16,
    ta: i16,
}

struct ExactFrameDraw {
    src: Rc<TexRef>,
    layer_a: i16,
    pixel_alpha: bool,
    mode_code: u8,
    t: i32,
    ta: i32,
    mask: Option<(Rc<TexRef>, i32)>,
    linear_filter: bool,
    x: f64,
    y: f64,
    draw_w: f64,
    draw_h: f64,
    clip: (i32, i32, u32, u32),
}

struct TransitionArgs {
    masked: bool,
    anchored: bool,
    dx: i64,
    dy: i64,
    blend: i64,
    blend2: i64,
}

struct TransitionRequest<'a> {
    base: &'a Rc<FrozenSurface>,
    base_pixels: Option<&'a Texture>,
    from: &'a Rc<FrozenSurface>,
    from_pixels: Option<&'a Texture>,
    to: &'a Rc<FrozenSurface>,
    to_pixels: Option<&'a Texture>,
    mask: Option<(&'a Rc<FrozenSurface>, Option<&'a Texture>)>,
    anchored: bool,
    dx: i64,
    dy: i64,
    blend: i64,
    blend2: i64,
}

pub(crate) struct SinkMemory {
    pub surfaces: usize,

    pub textures: usize,

    pub readback: usize,

    pub vertices: usize,

    pub exact: usize,
}

struct ProducedTexture {
    tick: u64,
    identity: usize,
    source: WeakStorageHandle,
    texture: Rc<TexRef>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct UploadKey {
    storage: usize,
    origin: (u32, u32),
    covered: (u32, u32),
    canvas: (u32, u32),
}

impl UploadKey {
    fn new(asset: &FrozenAsset) -> Self {
        let (origin, covered) = asset.region();
        let canvas = asset.canvas();
        Self {
            storage: asset.storage_identity(),
            origin,
            covered: (covered.width, covered.height),
            canvas: (canvas.width, canvas.height),
        }
    }
}

struct ResidentTexture {
    source: WeakStorageHandle,
    texture: Weak<TexRef>,
}

struct UploadedInput {
    source: WeakStorageHandle,
    id: u64,

    bytes: usize,

    tick: u64,

    used: u64,
}

#[cfg(target_os = "horizon")]
pub(crate) const SINK_INPUT_BUDGET_BYTES: usize = 32 * 1024 * 1024;

#[cfg(not(target_os = "horizon"))]
pub(crate) const SINK_INPUT_BUDGET_BYTES: usize = 128 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CpuFallback {
    InputShape,

    UnsupportedOp,

    FrameComposite,

    GpuFailure,

    Budget,
}

impl CpuFallback {
    pub const ALL: [Self; 5] = [
        Self::InputShape,
        Self::UnsupportedOp,
        Self::FrameComposite,
        Self::GpuFailure,
        Self::Budget,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::InputShape => "input_shape",
            Self::UnsupportedOp => "unsupported_op",
            Self::FrameComposite => "frame_composite",
            Self::GpuFailure => "gpu_failure",
            Self::Budget => "budget",
        }
    }
}

type FillKey = (u32, u32, u32, u32, [u8; 4], [u8; 4]);

struct FillInput {
    id: u64,
    bytes: usize,
    used: u64,
}

fn whole_texture(texture: &wgpu::Texture) -> wgpu::TexelCopyTextureInfo<'_> {
    wgpu::TexelCopyTextureInfo {
        texture,
        mip_level: 0,
        origin: wgpu::Origin3d::ZERO,
        aspect: wgpu::TextureAspect::All,
    }
}

enum Either<L, R> {
    Left(L),
    Right(R),
}

fn released_diag() -> Diag {
    Diag::recoverable("gpu.surface_sink.released", Boundary::Platform)
        .with_detail("the surface sink was released before this read")
}

fn vertex_stride() -> u64 {
    std::mem::size_of::<crate::wgpu::textures::Vertex>() as u64
}

pub struct SinkShared {
    ctx: GpuContext,
    pipelines: PipelineCache,

    exact: Option<ExactComposer>,
    gpu: TextureCache,
    targets: TargetSet,
    surfaces: LayerSurfaces,
    readback: ReadbackCache,
    vertices: Option<VertexSlot>,
    vertex_idle: u32,
    encoder: Option<wgpu::CommandEncoder>,
    uploads: HashMap<UploadKey, UploadedInput>,
    fill_inputs: HashMap<FillKey, FillInput>,
    input_bytes: usize,
    input_budget: usize,
    input_clock: u64,
    resident: HashMap<usize, ResidentTexture>,
    text_versions: HashMap<usize, text::PendingText>,
    outbound: Vec<u64>,
    produced: Vec<ProducedTexture>,
    pending: Option<ProducedTexture>,
    readback_samples: std::collections::VecDeque<u64>,
    resample_map_bytes: usize,

    pool_created: u64,

    pool_reused: u64,
    tick: u64,
    owner: Weak<RefCell<SinkShared>>,
    text: Rc<RefCell<crate::core::TextComposer>>,
    text_gpu: Rc<RefCell<crate::wgpu::text_gpu::TextGpuRenderer>>,

    pub stats: SurfaceSinkStats,
}

type TransformPass = ([i32; 4], [f32; 4], [u32; 4]);

fn transform_passes(op: &CgactFilterOp) -> Option<Vec<TransformPass>> {
    let blur = |mode: i32, radius: i64, alpha_aware: bool| {
        ([mode, radius as i32, 0, i32::from(alpha_aware)], [0.0; 4], [0; 4])
    };
    Some(match op {
        CgactFilterOp::Reverse => vec![([0, 0, 0, 0], [0.0; 4], [0; 4])],
        CgactFilterOp::Horizontal => vec![([1, 0, 0, 0], [0.0; 4], [0; 4])],
        CgactFilterOp::Vertical => vec![([2, 0, 0, 0], [0.0; 4], [0; 4])],
        CgactFilterOp::Meido(set) => vec![([3, *set as i32, 0, 0], [0.0; 4], [0; 4])],
        CgactFilterOp::Saido(set) => vec![([4, *set as i32, 0, 0], [0.0; 4], [0; 4])],
        CgactFilterOp::Akarusa(set) => vec![([5, *set as i32, 0, 0], [0.0; 4], [0; 4])],
        CgactFilterOp::Mono(set) => vec![([6, *set as i32, 0, 0], [0.0; 4], [0; 4])],
        CgactFilterOp::Sepia => vec![([7, 0, 0, 0], [0.0; 4], [0; 4])],
        CgactFilterOp::Mosaic(set) => vec![([8, *set as i32, 0, 0], [0.0; 4], [0; 4])],
        CgactFilterOp::Raster {
            sin_amp,
            cos_amp,
            phase,
        } => {
            let mode = match (sin_amp, cos_amp) {
                (0, _) => 17,
                (_, 0) => 16,
                _ => 18,
            };
            let amplitude = if *sin_amp == 0 { *cos_amp } else { *sin_amp };
            vec![([mode, amplitude as i32, *phase as i32, 0], [0.0; 4], [0; 4])]
        }
        CgactFilterOp::Blur { kind, set, alpha_aware } => {
            let radius = (*set).max(1);
            match kind {
                CgactBlurKind::HorizontalSliding => vec![blur(10, radius, *alpha_aware)],
                CgactBlurKind::VerticalSliding => vec![blur(11, radius, *alpha_aware)],
                CgactBlurKind::Box => vec![blur(10, radius, *alpha_aware), blur(11, radius, *alpha_aware)],
                CgactBlurKind::MultiScale => return None,
            }
        }
        CgactFilterOp::RectPaint(_)
        | CgactFilterOp::RectPaint2(_)
        | CgactFilterOp::RectPaint3(_)
        | CgactFilterOp::Trim(_) => return None,
    })
}

fn clip_axis(start: i64, end: i64, limit: u32) -> (u32, u32) {
    let left = start.clamp(0, i64::from(limit));
    let right = end.saturating_add(1).clamp(0, i64::from(limit));
    (left as u32, (right - left).max(0) as u32)
}

impl SinkShared {
    fn stage_output(&mut self, surface: &FrozenSurface, texture: Rc<TexRef>) {
        self.pending = match surface {
            FrozenSurface::Asset(asset) => Some(ProducedTexture {
                tick: self.tick,
                identity: asset.storage_identity(),
                source: asset.weak_storage_handle(),
                texture,
            }),
            FrozenSurface::Fill(_) => None,
        };
    }

    fn submit(&mut self) -> bool {
        let Some(buffer) = self.take_encoder() else {
            return false;
        };
        self.ctx.queue.submit(Some(buffer));
        self.after_external_submit();
        true
    }

    pub(crate) fn take_encoder(&mut self) -> Option<wgpu::CommandBuffer> {
        self.encoder.take().map(|encoder| encoder.finish())
    }

    pub(crate) fn after_external_submit(&mut self) {
        self.surfaces.after_submit(&self.ctx.queue);
        self.retire_groups();
        self.stats.submits = self.stats.submits.saturating_add(1);
        self.release_vertices();
    }

    pub(crate) fn settle(&mut self) {
        self.submit();
    }

    pub(crate) fn settle_frame(&mut self) {
        self.surfaces.after_submit(&self.ctx.queue);
        self.retire_groups();
        self.reset_uniform_ring();
    }

    fn reset_uniform_ring(&mut self) {
        if self.encoder.is_none()
            && let Some(exact) = &self.exact
        {
            exact.begin_frame();
        }
    }

    fn submit_buffer(&mut self, buffer: wgpu::CommandBuffer) {
        self.ctx.queue.submit(Some(buffer));
        self.after_external_submit();
    }

    fn release_vertices(&mut self) {
        if let Some(slot) = self.vertices.as_mut() {
            if slot.cursor == 0 {
                self.vertex_idle = self.vertex_idle.saturating_add(1);
            } else {
                self.vertex_idle = 0;
            }
            slot.cursor = 0;
        }
        if self.vertex_idle >= VERTEX_IDLE_FLUSHES
            && self
                .vertices
                .as_ref()
                .is_some_and(|slot| slot.capacity > VERTEX_IDLE_CAPACITY)
        {
            self.vertices = None;
        }
    }

    fn retire_groups(&mut self) {
        let retired = self.surfaces.take_retired();
        self.pipelines.forget_textures(&retired);
        if let Some(exact) = &self.exact {
            exact.forget_textures(&retired);
        }
        self.outbound.extend(retired);
        let pages = self.text_gpu.borrow_mut().take_sink_retired();
        self.pipelines.forget_textures(&pages);
        if let Some(exact) = &self.exact {
            exact.forget_textures(&pages);
        }
    }

    pub(crate) fn live_texture_ids(&self, out: &mut std::collections::BTreeSet<u64>) {
        self.surfaces.live_texture_ids(out);
        self.gpu.live_texture_ids(out);
        self.text_gpu.borrow().live_texture_ids(out);
        self.targets.live_texture_ids(out);
    }

    pub(crate) fn holds_texture(&self, id: u64) -> Vec<&'static str> {
        let mut holders = self
            .surfaces
            .holds_texture(id)
            .into_iter()
            .map(|holder| match holder {
                "surfaces.layers" => "sink.surfaces.layers",
                "surfaces.checked_out" => "sink.surfaces.checked_out",
                "surfaces.pending" => "sink.surfaces.pending",
                _ => "sink.surfaces.pool",
            })
            .collect::<Vec<_>>();
        if !self.gpu.holds_texture(id).is_empty() {
            holders.push("sink.textures");
        }
        if self.uploads.values().any(|input| input.id == id) {
            holders.push("sink.uploads");
        }
        if self.fill_inputs.values().any(|input| input.id == id) {
            holders.push("sink.fill_inputs");
        }
        if self.produced.iter().any(|produced| produced.texture.id == id) {
            holders.push("sink.produced");
        }
        if self.holds_text_texture(id) {
            holders.push("sink.text_batches");
        }
        holders
    }

    pub(crate) fn take_outbound(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.outbound)
    }

    fn acquire(&mut self, width: u32, height: u32, what: &'static str) -> Result<Rc<TexRef>, Diag> {
        let before = self.surfaces.stats();
        let result = match self.surfaces.acquire(&self.ctx, width, height, what) {
            Ok(texture) => Ok(texture),
            Err(diag) if diag.code.as_ref() == "gpu.surface.budget" => {
                self.submit();
                self.surfaces.recycle_completed();
                let retry = self.surfaces.acquire(&self.ctx, width, height, what);
                if retry
                    .as_ref()
                    .is_err_and(|diag| diag.code.as_ref() == "gpu.surface.budget")
                {
                    self.stats.budget_refusals = self.stats.budget_refusals.saturating_add(1);
                }
                retry
            }
            Err(diag) => Err(diag),
        };
        let after = self.surfaces.stats();
        self.pool_created += after.created.saturating_sub(before.created);
        self.pool_reused += after.reused.saturating_sub(before.reused);
        result
    }

    fn flush(&mut self) -> bool {
        self.finish_text();
        self.produced
            .retain(|produced| produced.tick == self.tick && produced.source.is_alive());
        let handed_over = self.encoder.is_some();
        self.stats.peak_live_textures = self.surfaces.peak_live();
        self.release_cold_uploads();
        self.release_fill_inputs();
        self.evict_uploads_to_budget();
        self.resident
            .retain(|_, entry| entry.source.is_alive() && entry.texture.strong_count() != 0);
        self.tick = self.tick.wrapping_add(1);
        self.surfaces.begin_frame(self.tick);
        self.retire_groups();
        if handed_over {
            self.stats.flushes = self.stats.flushes.saturating_add(1);
        }
        handed_over
    }

    pub(crate) fn audit_groups(&self) -> Vec<(u64, &'static str)> {
        let mut live = std::collections::BTreeSet::new();
        self.surfaces.live_texture_ids(&mut live);
        self.gpu.live_texture_ids(&mut live);
        self.text_gpu.borrow().live_texture_ids(&mut live);
        self.targets.live_texture_ids(&mut live);
        let mut pinned = self
            .pipelines
            .audit_groups(&live)
            .into_iter()
            .map(|(id, _)| (id, "sink.bind_groups"))
            .collect::<Vec<_>>();
        if let Some(exact) = &self.exact {
            pinned.extend(
                exact
                    .audit_groups(&live)
                    .into_iter()
                    .map(|(id, _)| (id, "sink.exact.bind_groups")),
            );
        }
        pinned
    }

    fn resident_texture(&self, asset: &FrozenAsset) -> Option<Rc<TexRef>> {
        let entry = self.resident.get(&asset.storage_identity())?;
        if !entry.source.matches(asset) || !asset.is_full() {
            return None;
        }
        entry.texture.upgrade()
    }

    fn resident(&self, source: &FrozenSurface) -> bool {
        let FrozenSurface::Asset(asset) = source else {
            return false;
        };
        self.uploads
            .get(&UploadKey::new(asset))
            .is_some_and(|input| input.source.matches(asset))
            || self.resident_texture(asset).is_some()
            || self.has_text(asset)
    }

    fn input_texture(&mut self, source: &FrozenSurface, pixels: Option<&Texture>) -> Result<Rc<TexRef>, Diag> {
        let FrozenSurface::Asset(asset) = source else {
            return self.fill_texture(source);
        };
        let identity = UploadKey::new(asset);
        let used = self.next_input_use();
        if let Some(input) = self
            .uploads
            .get_mut(&identity)
            .filter(|input| input.source.matches(asset))
        {
            input.tick = self.tick;
            input.used = used;
            return self
                .gpu
                .shared(input.id)
                .ok_or_else(|| Diag::fatal("gpu.surface_sink.upload", Boundary::Platform));
        }
        if let Some(texture) = self.resident_texture(asset) {
            return Ok(texture);
        }
        if let Some(texture) = self.text_input(asset)? {
            return Ok(texture);
        }
        let Some(pixels) = pixels else {
            return Err(Diag::recoverable("gpu.surface_sink.source", Boundary::Platform)
                .with_detail("a gpu-resident source lost its texture"));
        };
        let id = self.gpu.upload(
            &self.ctx,
            pixels.width,
            pixels.height,
            &pixels.rgba,
            "surface sink source",
        )?;
        let texture = self
            .gpu
            .shared(id)
            .ok_or_else(|| Diag::fatal("gpu.surface_sink.upload", Boundary::Platform))?;
        self.stats.upload_bytes = self.stats.upload_bytes.saturating_add(pixels.rgba.len() as u64);
        self.input_bytes = self.input_bytes.saturating_add(pixels.rgba.len());
        self.uploads.insert(
            identity,
            UploadedInput {
                source: asset.weak_storage_handle(),
                id,
                bytes: pixels.rgba.len(),
                tick: self.tick,
                used,
            },
        );
        if self.input_bytes > self.input_budget {
            self.submit();
            self.evict_uploads_to_budget();
        }
        Ok(texture)
    }

    fn next_input_use(&mut self) -> u64 {
        self.input_clock = self.input_clock.wrapping_add(1);
        self.input_clock
    }

    fn release_cold_uploads(&mut self) {
        let tick = self.tick;
        let cold: Vec<UploadKey> = self
            .uploads
            .iter()
            .filter(|(_, input)| input.tick != tick)
            .map(|(identity, _)| *identity)
            .collect();
        for identity in cold {
            if let Some(input) = self.uploads.remove(&identity) {
                self.input_bytes = self.input_bytes.saturating_sub(input.bytes);
                self.drop_input_texture(input.id);
            }
        }
    }

    fn release_fill_inputs(&mut self) {
        let inputs: Vec<FillInput> = self.fill_inputs.drain().map(|(_, input)| input).collect();
        for input in inputs {
            self.input_bytes = self.input_bytes.saturating_sub(input.bytes);
            self.drop_input_texture(input.id);
        }
    }

    fn evict_uploads_to_budget(&mut self) {
        if self.input_bytes <= self.input_budget {
            return;
        }
        while self.input_bytes > self.input_budget {
            let oldest_upload = self
                .uploads
                .iter()
                .min_by_key(|(_, input)| input.used)
                .map(|(identity, input)| (input.used, Either::Left(*identity)));
            let oldest_fill = self
                .fill_inputs
                .iter()
                .min_by_key(|(_, input)| input.used)
                .map(|(key, input)| (input.used, Either::Right(*key)));
            let victim = match (oldest_upload, oldest_fill) {
                (None, None) => break,
                (Some(upload), None) => upload,
                (None, Some(fill)) => fill,
                (Some(upload), Some(fill)) if fill.0 < upload.0 => fill,
                (Some(upload), Some(_)) => upload,
            };
            match victim.1 {
                Either::Left(identity) => {
                    let Some(input) = self.uploads.remove(&identity) else {
                        break;
                    };
                    self.drop_upload(&input);
                }
                Either::Right(key) => {
                    let Some(input) = self.fill_inputs.remove(&key) else {
                        break;
                    };
                    self.input_bytes = self.input_bytes.saturating_sub(input.bytes);
                    self.drop_input_texture(input.id);
                }
            }
        }
    }

    fn drop_upload(&mut self, input: &UploadedInput) {
        self.input_bytes = self.input_bytes.saturating_sub(input.bytes);
        self.drop_input_texture(input.id);
    }

    fn drop_input_texture(&mut self, id: u64) {
        self.gpu.remove(id, &mut self.pipelines);
        if let Some(exact) = &mut self.exact {
            exact.forget_textures(&[id]);
        }
    }

    fn write_vertices(&mut self, bytes: &[u8]) -> Result<(wgpu::Buffer, u32), Diag> {
        let needed = bytes.len() as u64;
        if self
            .vertices
            .as_ref()
            .is_none_or(|slot| slot.cursor + needed > slot.capacity)
        {
            let capacity = needed.next_power_of_two().max(64 * 1024);
            let buffer = self
                .ctx
                .checked_oom(&format!("surface sink vertices {capacity}B"), || {
                    self.ctx.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("yu-backend-wgpu surface sink vertices"),
                        size: capacity,
                        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    })
                })?;
            self.vertices = Some(VertexSlot {
                buffer,
                capacity,
                cursor: 0,
            });
        }
        let slot = self.vertices.as_mut().expect("vertex buffer created above");
        self.ctx.queue.write_buffer(&slot.buffer, slot.cursor, bytes);
        let first_vertex = (slot.cursor / vertex_stride()) as u32;
        slot.cursor += needed;
        Ok((slot.buffer.clone(), first_vertex))
    }

    fn paint(
        &mut self,
        source: &Rc<FrozenSurface>,
        pixels: Option<&Texture>,
        paint: Paint,
        region: (i64, i64, i64, i64),
        alpha_aware: Option<bool>,
    ) -> Result<GpuSurface, Diag> {
        let canvas = source.canvas();
        if canvas.width == 0 || canvas.height == 0 {
            return Err(Diag::recoverable("gpu.surface_sink.zero_size", Boundary::Platform)
                .with_detail("a zero-size canvas keeps the cpu kernel"));
        }
        let base = self.input_texture(source, pixels)?;
        let out = self.acquire(canvas.width, canvas.height, "surface sink paint")?;
        let x0 = region.0.max(0);
        let y0 = region.1.max(0);
        let x1 = region.2.min(i64::from(canvas.width) - 1);
        let y1 = region.3.min(i64::from(canvas.height) - 1);
        let mut plan = FramePlan::default();
        plan.textures.insert(out.id, out.texture.clone());
        plan.textures.insert(base.id, base.texture.clone());
        plan.views.insert(out.id, out.view.clone());
        let mut pass = PlannedPass {
            target: Some(PlannedTarget::Commands),
            ..PlannedPass::default()
        };
        pass.blits.push(BlitCmd {
            label: "surface sink base",
            source_id: base.id,
            dest_id: out.id,
            src_origin: (0, 0),
            dst_origin: (0, 0),
            width: canvas.width,
            height: canvas.height,
        });
        let mut vertices = None;
        if x1 >= x0 && y1 >= y0 {
            let (alpha_only, color) = match paint {
                Paint::Color(rgba) => (false, rgba.map(|v| f32::from(v) / 255.0)),
                Paint::Alpha(alpha) => (true, [0.0, 0.0, 0.0, f32::from(alpha) / 255.0]),
            };
            self.pipelines
                .ensure_render(&self.ctx, RenderKey::Paint { alpha_only })?;
            self.pipelines.ensure_paint_bind_group(&self.ctx, alpha_only, color)?;
            push_quad(
                &mut plan.vertices,
                canvas.width,
                canvas.height,
                QuadRectU32 {
                    x: f64::from(x0 as u32),
                    y: f64::from(y0 as u32),
                    width: (x1 - x0 + 1) as u32,
                    height: (y1 - y0 + 1) as u32,
                    alpha: 1.0,
                },
            );
            vertices = Some(self.write_vertices(bytemuck::cast_slice(&plan.vertices))?);
            let first_vertex = vertices.as_ref().map_or(0, |(_, first)| *first);
            pass.paints.push(PaintCmd {
                target_id: out.id,
                alpha_only,
                color: color.map(f32::to_bits),
                first_vertex,
            });
        }
        let SinkShared {
            ctx,
            pipelines,
            gpu,
            targets,
            encoder,
            ..
        } = self;
        let encoder = encoder.get_or_insert_with(|| {
            ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu surface sink"),
            })
        });
        encode_command_pass(
            &mut 0,
            &mut 0,
            pipelines,
            &pass,
            CommandPassEncodeCtx {
                encoder,
                plan: &plan,
                gpu,
                targets,
            },
            vertices.as_ref().map(|(buffer, _)| buffer),
        )?;
        self.stats.executed = self.stats.executed.saturating_add(1);
        let surface = self.gpu_output(&out, canvas, source.size());
        self.stage_output(&surface, out);
        Ok(GpuSurface { surface, alpha_aware })
    }

    fn copy_crop(
        &mut self,
        source: &Rc<FrozenSurface>,
        pixels: Option<&Texture>,
        region: yu_gfx::CopyRegion,
        display: yu_gfx::SizeU32,
    ) -> Result<GpuSurface, Diag> {
        let FrozenSurface::Asset(asset) = &**source else {
            return Err(Diag::recoverable("gpu.surface_sink.source", Boundary::Platform)
                .with_detail("only pixel-backed surfaces execute on the gpu"));
        };
        if display.width == 0 || display.height == 0 {
            return Err(Diag::recoverable("gpu.surface_sink.zero_size", Boundary::Platform)
                .with_detail("a zero-size copy keeps the cpu kernel"));
        }
        let base = self.input_texture(source, pixels)?;
        let canvas = source.canvas();
        let ((origin_x, origin_y), covered) = asset.region();
        let (x, y, x2, y2) = region.resolve(canvas.width, canvas.height);
        let (dx, width) = clip_axis(x, x2, covered.width);
        let (dy, height) = clip_axis(y, y2, covered.height);
        let out = self.acquire(display.width, display.height, "surface sink copy")?;
        let mut plan = FramePlan::default();
        plan.textures.insert(out.id, out.texture.clone());
        plan.textures.insert(base.id, base.texture.clone());
        plan.views.insert(out.id, out.view.clone());
        let SinkShared {
            ctx,
            pipelines,
            gpu,
            targets,
            encoder,
            ..
        } = self;
        let encoder = encoder.get_or_insert_with(|| {
            ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu surface sink"),
            })
        });
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: &out.view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })];
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            multiview_mask: None,
            label: Some("yu-backend-wgpu surface sink copy clear"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        }));
        if width > 0 && height > 0 {
            let pass = PlannedPass {
                target: Some(PlannedTarget::Commands),
                blits: vec![BlitCmd {
                    label: "surface sink copy",
                    source_id: base.id,
                    dest_id: out.id,
                    src_origin: (origin_x + dx, origin_y + dy),
                    dst_origin: (0, 0),
                    width,
                    height,
                }],
                ..PlannedPass::default()
            };
            encode_command_pass(
                &mut 0,
                &mut 0,
                pipelines,
                &pass,
                CommandPassEncodeCtx {
                    encoder,
                    plan: &plan,
                    gpu,
                    targets,
                },
                None,
            )?;
        }
        self.stats.executed = self.stats.executed.saturating_add(1);
        let surface = self.gpu_output(&out, display, display);
        self.stage_output(&surface, out);
        Ok(GpuSurface {
            surface,
            alpha_aware: None,
        })
    }

    fn resample(
        &mut self,
        source: &Rc<FrozenSurface>,
        pixels: Option<&Texture>,
        dst: yu_gfx::SizeU32,
        map_mode: u32,
        map_axes: &[i32],
    ) -> Result<GpuSurface, Diag> {
        if dst.width == 0 || dst.height == 0 {
            return Err(Diag::recoverable("gpu.surface_sink.zero_size", Boundary::Platform)
                .with_detail("a zero-size scale keeps the cpu kernel"));
        }
        let base = self.input_texture(source, pixels)?;
        let out = self.acquire(dst.width, dst.height, "surface sink scale")?;
        self.pipelines
            .ensure_render(&self.ctx, RenderKey::Program(Program::Resample))?;
        self.resample_map_bytes = map_axes.len() * 4;
        let map = wgpu::util::DeviceExt::create_buffer_init(
            &self.ctx.device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("yu-backend-wgpu resample map"),
                contents: bytemuck::cast_slice(map_axes),
                usage: wgpu::BufferUsages::STORAGE,
            },
        );
        let bind = self.pipelines.create_resample_bind_group(
            &self.ctx,
            ResampleBindGroupRequest {
                view: &base.view,
                region: (0, 0, 0, 0),
                dst: (dst.width, dst.height),
                bilinear: false,
                map_mode,
                map: map.as_entire_binding(),
            },
        )?;
        let SinkShared { ctx, encoder, .. } = self;
        let encoder = encoder.get_or_insert_with(|| {
            ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu surface sink"),
            })
        });
        let pipeline = self
            .pipelines
            .render(RenderKey::Program(Program::Resample))
            .ok_or_else(|| Diag::fatal("gpu.surface_sink.pipeline", Boundary::Platform))?;
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: &out.view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            multiview_mask: None,
            label: Some("yu-backend-wgpu surface sink resample"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        self.stats.executed = self.stats.executed.saturating_add(1);
        let surface = self.gpu_output(&out, dst, dst);
        self.stage_output(&surface, out);
        Ok(GpuSurface {
            surface,
            alpha_aware: None,
        })
    }

    fn merge(
        &mut self,
        lower: &Rc<FrozenSurface>,
        lower_pixels: Option<&Texture>,
        upper: &Rc<FrozenSurface>,
        upper_pixels: Option<&Texture>,
        blend: yu_gfx::surface::merge::Blend,
    ) -> Result<GpuSurface, Diag> {
        let canvas = lower.canvas();
        if canvas.width == 0 || canvas.height == 0 {
            return Err(Diag::recoverable("gpu.surface_sink.zero_size", Boundary::Platform)
                .with_detail("a zero-size merge keeps the cpu kernel"));
        }
        let lower_tex = self.input_texture(lower, lower_pixels)?;
        let upper_tex = self.input_texture(upper, upper_pixels)?;
        let out = self.acquire(canvas.width, canvas.height, "surface sink merge")?;
        let src_alpha = blend.src_alpha.clamp(0, 256);
        let dst_alpha = blend.dst_alpha.clamp(0, 256);
        let (dx, dy) = (blend.offset.0 as i32, blend.offset.1 as i32);
        let (program, bind) = if blend.second {
            self.pipelines
                .ensure_render(&self.ctx, RenderKey::Program(Program::Composite))?;
            (
                Program::Composite,
                self.pipelines.create_composite_bind_group(
                    &self.ctx,
                    &lower_tex.view,
                    &upper_tex.view,
                    CompositeBindParams {
                        mode: 0,
                        src_layer_alpha: src_alpha,
                        dst_layer_alpha: dst_alpha,
                        dx,
                        dy,
                    },
                    lower_tex.id,
                    upper_tex.id,
                )?,
            )
        } else {
            self.pipelines
                .ensure_render(&self.ctx, RenderKey::Program(Program::Merge))?;
            (
                Program::Merge,
                self.pipelines.create_layer_merge_bind_group(
                    &self.ctx,
                    &lower_tex.view,
                    &upper_tex.view,
                    LayerMergeBindParams {
                        src_layer_alpha: src_alpha,
                        dst_layer_alpha: 256,
                        origin: (0, 0),
                        dx,
                        dy,
                    },
                    lower_tex.id,
                    upper_tex.id,
                )?,
            )
        };
        self.draw_fullscreen(&out, program, &bind)?;
        self.stats.executed = self.stats.executed.saturating_add(1);
        let surface = self.gpu_output(&out, canvas, lower.size());
        self.stage_output(&surface, out);
        Ok(GpuSurface {
            surface,
            alpha_aware: None,
        })
    }

    fn resize(
        &mut self,
        source: &Rc<FrozenSurface>,
        pixels: Option<&Texture>,
        (x, y, x2, y2): (i64, i64, i64, i64),
    ) -> Result<GpuSurface, Diag> {
        let canvas = source.canvas();
        let (w, h) = (i64::from(canvas.width), i64::from(canvas.height));
        let (new_w, new_h) = (w + x + x2, h + y + y2);
        if w <= 0 || h <= 0 || new_w < 1 || new_h < 1 || new_w > 0x2000 || new_h > 0x2000 {
            return Err(Diag::recoverable("gpu.surface_sink.resize", Boundary::Platform)
                .with_detail("an out-of-range resize keeps the cpu kernel"));
        }
        let base = self.input_texture(source, pixels)?;
        let out = self.acquire(new_w as u32, new_h as u32, "surface sink resize")?;
        let mut plan = FramePlan::default();
        plan.textures.insert(out.id, out.texture.clone());
        plan.textures.insert(base.id, base.texture.clone());
        plan.views.insert(out.id, out.view.clone());
        let SinkShared {
            ctx,
            pipelines,
            gpu,
            targets,
            encoder,
            ..
        } = self;
        let encoder = encoder.get_or_insert_with(|| {
            ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu surface sink"),
            })
        });
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: &out.view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color {
                    r: 128.0 / 255.0,
                    g: 128.0 / 255.0,
                    b: 128.0 / 255.0,
                    a: 0.0,
                }),
                store: wgpu::StoreOp::Store,
            },
        })];
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            multiview_mask: None,
            label: Some("yu-backend-wgpu surface sink resize clear"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        }));
        let (sx0, sy0) = ((-x).max(0), (-y).max(0));
        let (dx0, dy0) = (x.max(0), y.max(0));
        let copy_w = (w - sx0).min(new_w - dx0);
        let copy_h = (h - sy0).min(new_h - dy0);
        if copy_w > 0 && copy_h > 0 {
            let pass = PlannedPass {
                target: Some(PlannedTarget::Commands),
                blits: vec![BlitCmd {
                    label: "surface sink resize",
                    source_id: base.id,
                    dest_id: out.id,
                    src_origin: (sx0 as u32, sy0 as u32),
                    dst_origin: (dx0 as u32, dy0 as u32),
                    width: copy_w as u32,
                    height: copy_h as u32,
                }],
                ..PlannedPass::default()
            };
            encode_command_pass(
                &mut 0,
                &mut 0,
                pipelines,
                &pass,
                CommandPassEncodeCtx {
                    encoder,
                    plan: &plan,
                    gpu,
                    targets,
                },
                None,
            )?;
        }
        self.stats.executed = self.stats.executed.saturating_add(1);
        let size = yu_gfx::SizeU32 {
            width: new_w as u32,
            height: new_h as u32,
        };
        let surface = self.gpu_output(&out, size, size);
        self.stage_output(&surface, out);
        Ok(GpuSurface {
            surface,
            alpha_aware: None,
        })
    }

    fn fill(
        &mut self,
        source: &Rc<FrozenSurface>,
        pixels: Option<&Texture>,
        rgba: [u8; 4],
    ) -> Result<GpuSurface, Diag> {
        let canvas = source.canvas();
        if canvas.width == 0 || canvas.height == 0 {
            return Err(Diag::recoverable("gpu.surface_sink.zero_size", Boundary::Platform)
                .with_detail("a zero-size fill keeps the cpu kernel"));
        }
        let _ = self.input_texture(source, pixels)?;
        let out = self.acquire(canvas.width, canvas.height, "surface sink fill")?;
        let SinkShared { ctx, encoder, .. } = self;
        let encoder = encoder.get_or_insert_with(|| {
            ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu surface sink"),
            })
        });
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: &out.view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color {
                    r: f64::from(rgba[0]) / 255.0,
                    g: f64::from(rgba[1]) / 255.0,
                    b: f64::from(rgba[2]) / 255.0,
                    a: f64::from(rgba[3]) / 255.0,
                }),
                store: wgpu::StoreOp::Store,
            },
        })];
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            multiview_mask: None,
            label: Some("yu-backend-wgpu surface sink fill"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        }));
        self.stats.executed = self.stats.executed.saturating_add(1);
        let surface = self.gpu_output(&out, canvas, source.size());
        self.stage_output(&surface, out);
        Ok(GpuSurface {
            surface,
            alpha_aware: None,
        })
    }

    fn transform(
        &mut self,
        source: &Rc<FrozenSurface>,
        pixels: Option<&Texture>,
        passes: &[TransformPass],
    ) -> Result<GpuSurface, Diag> {
        let canvas = source.canvas();
        if canvas.width == 0 || canvas.height == 0 {
            return Err(Diag::recoverable("gpu.surface_sink.zero_size", Boundary::Platform)
                .with_detail("a zero-size filter keeps the cpu kernel"));
        }
        let base = self.input_texture(source, pixels)?;
        self.pipelines
            .ensure_render(&self.ctx, RenderKey::Program(Program::Transform))?;
        let mut current = base;
        let last = passes.len().saturating_sub(1);
        for (index, (params, m, n)) in passes.iter().enumerate() {
            let out = if index == last {
                self.acquire(canvas.width, canvas.height, "surface sink filter")?
            } else {
                self.acquire(canvas.width, canvas.height, "surface sink filter pass")?
            };
            let bind =
                self.pipelines
                    .create_transform_bind_group(&self.ctx, &current.view, *params, *m, *n, current.id)?;
            self.draw_fullscreen(&out, Program::Transform, &bind)?;
            current = out;
        }
        self.stats.executed = self.stats.executed.saturating_add(1);
        let surface = self.gpu_output(&current, canvas, source.size());
        self.stage_output(&surface, current);
        Ok(GpuSurface {
            surface,
            alpha_aware: None,
        })
    }

    fn transition(&mut self, request: TransitionRequest<'_>) -> Result<GpuSurface, Diag> {
        let TransitionRequest {
            base,
            base_pixels,
            from,
            from_pixels,
            to,
            to_pixels,
            mask,
            anchored,
            dx,
            dy,
            blend,
            blend2,
        } = request;
        let canvas = base.canvas();
        if canvas.width == 0 || canvas.height == 0 {
            return Err(Diag::recoverable("gpu.surface_sink.zero_size", Boundary::Platform)
                .with_detail("a zero-size transition keeps the cpu kernel"));
        }
        let base_tex = self.any_input_texture(base, base_pixels)?;
        let from_tex = self.any_input_texture(from, from_pixels)?;
        let to_tex = self.any_input_texture(to, to_pixels)?;
        let (dx, dy) = (
            i32::try_from(dx).map_err(|_| {
                Diag::recoverable("gpu.surface_sink.transition", Boundary::Platform).with_detail("dx overflows i32")
            })?,
            i32::try_from(dy).map_err(|_| {
                Diag::recoverable("gpu.surface_sink.transition", Boundary::Platform).with_detail("dy overflows i32")
            })?,
        );
        let out = if anchored {
            let mask_tex = match mask {
                Some((surface, pixels)) => self.any_input_texture(surface, pixels)?,
                None => Rc::clone(&to_tex),
            };
            self.pipelines
                .ensure_render(&self.ctx, RenderKey::Program(Program::Transition))?;
            let bind = self.pipelines.create_anchor_transition_bind_group(
                &self.ctx,
                [&base_tex.view, &from_tex.view, &to_tex.view, &mask_tex.view],
                AnchorTransitionBindParams {
                    tex_ids: [base_tex.id, from_tex.id, to_tex.id, mask_tex.id],
                    mode: u32::from(mask.is_some()),
                    dx,
                    dy,
                    progress: i32::try_from(blend.clamp(-1, 1_000_000)).unwrap_or(i32::MAX),
                    contrast: i32::try_from(blend2.clamp(-1, 1_000_000)).unwrap_or(i32::MAX),
                },
            )?;
            let out = self.acquire(canvas.width, canvas.height, "surface sink transition")?;
            self.draw_fullscreen(&out, Program::Transition, &bind)?;
            out
        } else {
            let f = (blend.clamp(0, 255) as u32) + 1;
            if (f >= 256 || from_tex.id == to_tex.id) && to_tex.width == canvas.width && to_tex.height == canvas.height
            {
                let surface = self.gpu_output(&to_tex, canvas, base.size());
                self.stats.executed = self.stats.executed.saturating_add(1);
                return Ok(GpuSurface {
                    surface,
                    alpha_aware: Some(true),
                });
            }
            self.pipelines
                .ensure_render(&self.ctx, RenderKey::Program(Program::Lerp))?;
            let bind = self.pipelines.create_lerp_bind_group(
                &self.ctx,
                [&from_tex.view, &to_tex.view],
                LerpBindParams {
                    tex_ids: [from_tex.id, to_tex.id],
                    f,
                    output_width: canvas.width,
                },
            )?;
            let out = self.acquire(canvas.width, canvas.height, "surface sink transition")?;
            self.draw_fullscreen(&out, Program::Lerp, &bind)?;
            out
        };
        self.stats.executed = self.stats.executed.saturating_add(1);
        let surface = self.gpu_output(&out, canvas, base.size());
        self.stage_output(&surface, out);
        Ok(GpuSurface {
            surface,
            alpha_aware: Some(true),
        })
    }

    fn source_pixels_shared(&self, surface: &FrozenSurface) -> Result<Option<Rc<Texture>>, Diag> {
        if self.resident(surface) {
            return Ok(None);
        }
        surface.read_pixels().map(Some)
    }

    fn any_input_texture(&mut self, surface: &FrozenSurface, pixels: Option<&Texture>) -> Result<Rc<TexRef>, Diag> {
        match surface {
            FrozenSurface::Fill(_) => {
                let texture = surface.to_texture();
                let id = self.gpu.upload(
                    &self.ctx,
                    texture.width,
                    texture.height,
                    &texture.rgba,
                    "surface sink fill input",
                )?;
                self.stats.upload_bytes = self.stats.upload_bytes.saturating_add(texture.rgba.len() as u64);
                self.gpu
                    .shared(id)
                    .ok_or_else(|| Diag::fatal("gpu.surface_sink.upload", Boundary::Platform))
            }

            FrozenSurface::Asset(_) => self.input_texture(surface, pixels),
        }
    }

    fn fill_texture(&mut self, source: &FrozenSurface) -> Result<Rc<TexRef>, Diag> {
        let FrozenSurface::Fill(fill) = source else {
            return Err(Diag::recoverable("gpu.surface_sink.source", Boundary::Platform)
                .with_detail("only pixel-backed surfaces execute on the gpu"));
        };
        if fill.covered != fill.canvas && fill.covered != (yu_gfx::SizeU32 { width: 1, height: 1 }) {
            return Err(Diag::recoverable("gpu.surface_sink.source", Boundary::Platform)
                .with_detail("a cropped fill keeps the cpu kernel"));
        }
        let key: FillKey = (
            fill.canvas.width,
            fill.canvas.height,
            fill.covered.width,
            fill.covered.height,
            fill.rgba,
            fill.padding,
        );
        let used = self.next_input_use();
        if let Some(input) = self.fill_inputs.get_mut(&key) {
            input.used = used;
            return self
                .gpu
                .shared(input.id)
                .ok_or_else(|| Diag::fatal("gpu.surface_sink.fill", Boundary::Platform));
        }
        let bytes = fill.canvas.width as usize * fill.canvas.height as usize * 4;
        let id = self.gpu.clear_texture(
            &self.ctx,
            fill.canvas.width,
            fill.canvas.height,
            "surface sink fill source",
        )?;
        let base = self
            .gpu
            .shared(id)
            .ok_or_else(|| Diag::fatal("gpu.surface_sink.fill", Boundary::Platform))?;
        if fill.covered == fill.canvas {
            self.clear_texture(&base, fill.rgba)?;
        } else {
            let dot = self.gpu.clear_texture(&self.ctx, 1, 1, "surface sink fill pixel")?;
            let dot = self
                .gpu
                .shared(dot)
                .ok_or_else(|| Diag::fatal("gpu.surface_sink.fill", Boundary::Platform))?;
            self.clear_texture(&dot, fill.rgba)?;
            self.clear_texture(&base, fill.padding)?;
            let SinkShared { ctx, encoder, .. } = self;
            let encoder = encoder.get_or_insert_with(|| {
                ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("yu-backend-wgpu surface sink"),
                })
            });
            encoder.copy_texture_to_texture(
                whole_texture(&dot.texture),
                whole_texture(&base.texture),
                wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            );
            let dot_id = dot.id;
            drop(dot);
            self.drop_input_texture(dot_id);
        }
        self.input_bytes = self.input_bytes.saturating_add(bytes);
        self.fill_inputs.insert(key, FillInput { id, bytes, used });
        Ok(base)
    }

    fn clear_texture(&mut self, out: &Rc<TexRef>, rgba: [u8; 4]) -> Result<(), Diag> {
        let SinkShared { ctx, encoder, .. } = self;
        let encoder = encoder.get_or_insert_with(|| {
            ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu surface sink"),
            })
        });
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: &out.view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color {
                    r: f64::from(rgba[0]) / 255.0,
                    g: f64::from(rgba[1]) / 255.0,
                    b: f64::from(rgba[2]) / 255.0,
                    a: f64::from(rgba[3]) / 255.0,
                }),
                store: wgpu::StoreOp::Store,
            },
        })];
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("yu-backend-wgpu surface sink composite clear"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        }));
        Ok(())
    }

    fn paint_onto(
        &mut self,
        out: &Rc<TexRef>,
        alpha_only: bool,
        rgba: [u8; 4],
        region: (i64, i64, i64, i64),
    ) -> Result<(), Diag> {
        let (width, height) = (out.width, out.height);
        let (x, y, x2, y2) = region;
        let (x0, y0) = (x.max(0), y.max(0));
        let (x1, y1) = (x2.min(i64::from(width) - 1), y2.min(i64::from(height) - 1));
        if x1 < x0 || y1 < y0 {
            return Ok(());
        }
        let color = if alpha_only {
            [0.0, 0.0, 0.0, f32::from(rgba[3]) / 255.0]
        } else {
            rgba.map(|v| f32::from(v) / 255.0)
        };
        self.pipelines
            .ensure_render(&self.ctx, RenderKey::Paint { alpha_only })?;
        self.pipelines.ensure_paint_bind_group(&self.ctx, alpha_only, color)?;
        let mut plan = FramePlan::default();
        plan.textures.insert(out.id, out.texture.clone());
        plan.views.insert(out.id, out.view.clone());
        push_quad(
            &mut plan.vertices,
            width,
            height,
            QuadRectU32 {
                x: f64::from(x0 as u32),
                y: f64::from(y0 as u32),
                width: (x1 - x0 + 1) as u32,
                height: (y1 - y0 + 1) as u32,
                alpha: 1.0,
            },
        );
        let vertices = self.write_vertices(bytemuck::cast_slice(&plan.vertices))?;
        let first_vertex = vertices.1;
        let mut pass = PlannedPass {
            target: Some(PlannedTarget::Commands),
            ..PlannedPass::default()
        };
        pass.paints.push(PaintCmd {
            target_id: out.id,
            alpha_only,
            color: color.map(f32::to_bits),
            first_vertex,
        });
        let SinkShared {
            ctx,
            pipelines,
            gpu,
            targets,
            encoder,
            ..
        } = self;
        let encoder = encoder.get_or_insert_with(|| {
            ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu surface sink"),
            })
        });
        encode_command_pass(
            &mut 0,
            &mut 0,
            pipelines,
            &pass,
            CommandPassEncodeCtx {
                encoder,
                plan: &plan,
                gpu,
                targets,
            },
            Some(&vertices.0),
        )?;
        Ok(())
    }

    fn compose(&mut self, spec: &GpuCompositePlan) -> Result<Rc<TexRef>, Diag> {
        if self.exact.is_none() {
            return Err(Diag::recoverable("gpu.surface_sink.compose", Boundary::Platform)
                .with_detail("exact composition is disabled; the cpu composite runs"));
        }
        let (width, height) = (spec.size.width, spec.size.height);
        if width == 0 || height == 0 {
            return Err(Diag::recoverable("gpu.surface_sink.zero_size", Boundary::Platform)
                .with_detail("a zero-size composite keeps the cpu kernel"));
        }
        let out = self.acquire(width, height, "surface sink composite")?;
        self.clear_texture(&out, spec.clear)?;
        for layer in &spec.layers {
            if layer.width == 0 || layer.height == 0 {
                continue;
            }
            let (src_tex, src_w, src_h) = if let Some(rgba) = layer.solid {
                let id = self.gpu.ensure_solid_color(&self.ctx, rgba)?;
                let tex = self
                    .gpu
                    .shared(id)
                    .ok_or_else(|| Diag::fatal("gpu.surface_sink.solid", Boundary::Platform))?;
                (tex, 1, 1)
            } else {
                let pixels = self.source_pixels_shared(&layer.source)?;
                let tex = self.any_input_texture(&layer.source, pixels.as_deref())?;
                if tex.width != layer.width || tex.height != layer.height {
                    return Err(Diag::recoverable("gpu.surface_sink.compose", Boundary::Platform)
                        .with_detail("a clipped or scaled layer keeps the cpu composite"));
                }
                (tex, layer.width, layer.height)
            };
            if self.exact.as_ref().is_some_and(|exact| exact.uniform_room() == 0) {
                self.submit();
                self.reset_uniform_ring();
            }
            let SinkShared {
                ctx, exact, encoder, ..
            } = self;
            let (Some(exact), Some(encoder)) = (exact.as_ref(), encoder.as_mut()) else {
                return Err(Diag::fatal("gpu.surface_sink.compose", Boundary::Platform)
                    .with_detail("the exact composer vanished mid-composite"));
            };
            exact.encode_draw(
                ctx,
                encoder,
                ExactDrawCall {
                    dst_tex: &out.texture,
                    dst_view: &out.view,
                    dst_key: out.id,
                    src_view: &src_tex.view,
                    src_key: src_tex.id,
                    mask_view: None,
                    mask_key: 0,
                    params: ExactGpuParams {
                        dst_w: width,
                        dst_h: height,
                        src_tex_w: src_w,
                        src_tex_h: src_h,
                        mask_tex_w: 0,
                        mask_tex_h: 0,
                        clip_x0: layer.dst_x as i32,
                        clip_y0: layer.dst_y as i32,
                        clip_w: layer.width,
                        clip_h: layer.height,
                        layer_a: i32::from(layer.layer_a),
                        mode_code: u32::from(layer.mode_code),
                        flags: if layer.pixel_alpha { 513 } else { 512 },
                        t: 0,
                        ta: 0,
                        pad0: 0,
                        left: layer.dst_x as f32,
                        top: layer.dst_y as f32,
                        dest_w: layer.width as f32,
                        dest_h: layer.height as f32,
                        uv0: 0.0,
                        uv1: 0.0,
                        uv2: 1.0,
                        uv3: 1.0,
                    },
                },
            );
        }
        for &(alpha_only, rgba, region) in &spec.paints {
            let full = (0, 0, i64::from(width) - 1, i64::from(height) - 1);
            self.paint_onto(&out, alpha_only, rgba, region.unwrap_or(full))?;
        }
        self.stats.executed = self.stats.executed.saturating_add(1);
        self.stats.composites = self.stats.composites.saturating_add(1);
        Ok(out)
    }

    fn frame_texture(
        &mut self,
        frame: &yu_gfx::CompositorFrame,
        texture: &yu_gfx::TextureRef,
        fill: Option<[u8; 4]>,
        offscreens: &HashMap<LayerId, Rc<TexRef>>,
    ) -> Result<Option<Rc<TexRef>>, Diag> {
        match texture {
            yu_gfx::TextureRef::Snapshot(id) => {
                let surface = frame.frozen_pixels.get(id).ok_or_else(|| {
                    Diag::recoverable("gpu.surface_sink.frame", Boundary::Platform)
                        .with_detail("the frozen frame lacks a snapshot it references")
                })?;
                let pixels = self.source_pixels_shared(surface)?;
                Ok(Some(self.any_input_texture(surface, pixels.as_deref())?))
            }

            yu_gfx::TextureRef::SolidBlack1x1 => {
                let id = self
                    .gpu
                    .ensure_solid_color(&self.ctx, fill.unwrap_or(crate::core::texture::SOLID_BLACK_PX))?;
                Ok(self.gpu.shared(id))
            }

            yu_gfx::TextureRef::Offscreen(id) => Ok(offscreens.get(id).cloned()),

            yu_gfx::TextureRef::None => Ok(None),

            yu_gfx::TextureRef::Asset(_) | yu_gfx::TextureRef::Movie { .. } => {
                Err(Diag::recoverable("gpu.surface_sink.frame", Boundary::Platform)
                    .with_detail("the frozen frame still names a raw asset"))
            }
        }
    }

    fn exact_clip(out: &Rc<TexRef>, x: f64, y: f64, draw_w: f64, draw_h: f64) -> (i32, i32, u32, u32) {
        let left = if draw_w < 0.0 { x + draw_w } else { x };
        let top = if draw_h < 0.0 { y + draw_h } else { y };
        let x0 = left.floor().max(0.0);
        let y0 = top.floor().max(0.0);
        let x1 = (left + draw_w.abs()).ceil().min(f64::from(out.width));
        let y1 = (top + draw_h.abs()).ceil().min(f64::from(out.height));
        let w = (x1 - x0).max(0.0).min(f64::from(u32::MAX));
        let h = (y1 - y0).max(0.0).min(f64::from(u32::MAX));
        (x0 as i32, y0 as i32, w as u32, h as u32)
    }

    fn exact_submit(&mut self, out: &Rc<TexRef>, call: ExactFrameDraw) -> Result<(), Diag> {
        if self.exact.as_ref().is_some_and(|exact| exact.uniform_room() == 0) {
            self.submit();
            self.reset_uniform_ring();
        }
        let SinkShared {
            ctx, exact, encoder, ..
        } = self;
        let (Some(exact), encoder) = (exact.as_ref(), encoder) else {
            return Err(Diag::fatal("gpu.surface_sink.compose", Boundary::Platform)
                .with_detail("the exact composer vanished mid-frame"));
        };
        let encoder = encoder.get_or_insert_with(|| {
            ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu surface sink"),
            })
        });
        let params = ExactDrawParams {
            src_key: call.src.id,
            src_view: call.src.view.clone(),
            layer_a: call.layer_a,
            pixel_alpha: call.pixel_alpha,
            mode_code: call.mode_code,
            t: call.t,
            ta: call.ta,
            mask_tex_id: call.mask.as_ref().map(|(mask, _)| mask.id),
            mask_size: call.mask.as_ref().map_or((0, 0), |(mask, _)| (mask.width, mask.height)),
            mask_flags: call.mask.as_ref().map_or(0, |(_, flags)| *flags as u32),
            linear_filter: call.linear_filter,
            x: call.x,
            y: call.y,
            draw_w: call.draw_w,
            draw_h: call.draw_h,
            src_size: (call.src.width, call.src.height),
            uv: [0.0, 0.0, 1.0, 1.0],
            clip_x0: call.clip.0,
            clip_y0: call.clip.1,
            clip_w: call.clip.2,
            clip_h: call.clip.3,
        };
        if params.layer_a <= 0 || params.clip_w == 0 || params.clip_h == 0 {
            return Ok(());
        }
        let mask_view = call.mask.map(|(mask, _)| mask.view.clone());
        let gpu = exact_gpu_params(out.width, out.height, &params, mask_view.as_ref());
        exact.encode_draw(
            ctx,
            encoder,
            ExactDrawCall {
                dst_tex: &out.texture,
                dst_view: &out.view,
                dst_key: out.id,
                src_view: &call.src.view,
                src_key: call.src.id,
                mask_view: mask_view.as_ref(),
                mask_key: params.mask_tex_id.unwrap_or(0),
                params: gpu,
            },
        );
        Ok(())
    }

    fn frame_draw(&mut self, call: FrameDrawCall<'_>, out: &Rc<TexRef>) -> Result<(), Diag> {
        let FrameDrawCall {
            layer,
            src,
            size,
            filter,
            mask,
            t,
            ta,
        } = call;
        if !layer.visible || layer.status != yu_gfx::LayerStatus::Executable || layer.alpha <= 0 {
            return Ok(());
        }
        let (width, height) = size;
        if width == 0 || height == 0 {
            return Ok(());
        }
        let (scale_x, scale_y) = layer.affine_scale();
        let (x, y) = (layer.transform.x, layer.transform.y);
        let (draw_w, draw_h) = (f64::from(width) * scale_x, f64::from(height) * scale_y);
        if draw_w == 0.0 || draw_h == 0.0 {
            return Ok(());
        }
        self.exact_submit(
            out,
            ExactFrameDraw {
                src,
                layer_a: layer.alpha,
                pixel_alpha: layer.alpha_aware,
                mode_code: layer.blend.code(),
                t: i32::from(t),
                ta: i32::from(ta),
                mask,
                linear_filter: filter == crate::wgpu::pipelines::FilterKind::Linear,
                x,
                y,
                draw_w,
                draw_h,
                clip: Self::exact_clip(out, x, y, draw_w, draw_h),
            },
        )
    }

    fn frame_draw_layer(
        &mut self,
        frame: &yu_gfx::CompositorFrame,
        layer: &yu_gfx::Layer,
        out: &Rc<TexRef>,
        offscreens: &HashMap<LayerId, Rc<TexRef>>,
    ) -> Result<(), Diag> {
        let Some(src) = self.frame_texture(frame, &layer.texture, layer.fill, offscreens)? else {
            return Ok(());
        };
        let (natural_w, natural_h) = (src.width, src.height);
        let size = layer
            .image_size()
            .map_or((natural_w, natural_h), |size| (size.width, size.height));
        let filter = crate::wgpu::frame::passes::pick_filter(frame, natural_w, natural_h, size.0, size.1);
        self.frame_draw(
            FrameDrawCall {
                layer,
                src,
                size,
                filter,
                mask: None,
                t: 0,
                ta: 0,
            },
            out,
        )
    }

    fn frame_draw_group(
        &mut self,
        frame: &yu_gfx::CompositorFrame,
        group: &yu_gfx::op::GroupDraw,
        out: &Rc<TexRef>,
        offscreens: &HashMap<LayerId, Rc<TexRef>>,
    ) -> Result<(), Diag> {
        let Some(src) = offscreens.get(&group.offscreen).cloned() else {
            return Ok(());
        };
        let size = (src.width, src.height);
        if size.0 == 0 || size.1 == 0 {
            return Ok(());
        }
        let filter = crate::wgpu::pipelines::FilterKind::from_mode(frame.filter.mag);
        self.frame_draw(
            FrameDrawCall {
                layer: &group.layer,
                src,
                size,
                filter,
                mask: None,
                t: 0,
                ta: 0,
            },
            out,
        )
    }

    fn frame_draw_transition(
        &mut self,
        frame: &yu_gfx::CompositorFrame,
        transition: &yu_gfx::TransitionDraw,
        out: &Rc<TexRef>,
        offscreens: &HashMap<LayerId, Rc<TexRef>>,
    ) -> Result<(), Diag> {
        let layer = &transition.layer;
        if !layer.visible {
            return Ok(());
        }
        let Some(to) = &transition.to else {
            return self.frame_draw_layer(frame, layer, out, offscreens);
        };
        let Some(from) = self.frame_texture(frame, &transition.from, None, offscreens)? else {
            return Ok(());
        };
        let mask_ref = transition.to_base.as_ref().unwrap_or(to);
        let Some(mask) = self.frame_texture(frame, mask_ref, None, offscreens)? else {
            return Ok(());
        };
        let size = layer
            .image_size()
            .map_or((from.width, from.height), |size| (size.width, size.height));
        let filter = crate::wgpu::frame::passes::pick_filter(frame, from.width, from.height, size.0, size.1);
        let flags = i32::from(transition.mask_transform.reverse)
            | (i32::from(transition.mask_transform.flip_h) << 1)
            | (i32::from(transition.mask_transform.flip_v) << 2);
        self.frame_draw(
            FrameDrawCall {
                layer,
                src: from,
                size,
                filter,
                mask: Some((mask, flags)),
                t: transition.t,
                ta: transition.ta,
            },
            out,
        )
    }

    fn render_frame_pass(
        &mut self,
        frame: &yu_gfx::CompositorFrame,
        pass: &yu_gfx::pass::Pass,
        out: &Rc<TexRef>,
        offscreens: &HashMap<LayerId, Rc<TexRef>>,
    ) -> Result<(), Diag> {
        for op in &pass.ops {
            match op {
                yu_gfx::Op::Layer(layer) => self.frame_draw_layer(frame, layer, out, offscreens)?,

                yu_gfx::Op::Group(group) => self.frame_draw_group(frame, group, out, offscreens)?,

                yu_gfx::Op::Transition(transition) => self.frame_draw_transition(frame, transition, out, offscreens)?,

                yu_gfx::Op::Mask(_) => {}
            }
        }
        Ok(())
    }

    fn compose_frame(
        &mut self,
        frame: &yu_gfx::CompositorFrame,
        target: &yu_gfx::pass::PassTarget,
    ) -> Result<Rc<TexRef>, Diag> {
        if self.exact.is_none() {
            return Err(Diag::recoverable("gpu.surface_sink.compose", Boundary::Platform)
                .with_detail("exact composition is disabled; the cpu composite runs"));
        }
        let mut offscreens: HashMap<LayerId, Rc<TexRef>> = HashMap::new();
        for pass in &frame.passes {
            let yu_gfx::pass::PassTarget::Offscreen(id) = &pass.target else {
                continue;
            };
            let (width, height) = crate::wgpu::frame::passes::group_surface_size(frame, id);
            if width == 0 || height == 0 {
                continue;
            }
            let out = self.acquire(width, height, "surface sink frame group")?;
            let clear = pass.clear.unwrap_or_else(|| yu_gfx::Clear::explicit([0; 4])).rgba;
            self.clear_texture(&out, clear)?;
            self.render_frame_pass(frame, pass, &out, &offscreens)?;
            offscreens.insert(id.clone(), out);
        }
        let (width, height) = match target {
            yu_gfx::pass::PassTarget::Screen => (frame.viewport.width, frame.viewport.height),

            yu_gfx::pass::PassTarget::Offscreen(id) => crate::wgpu::frame::passes::group_surface_size(frame, id),
        };
        if width == 0 || height == 0 {
            return Err(Diag::recoverable("gpu.surface_sink.zero_size", Boundary::Platform)
                .with_detail("a zero-size frame target keeps the cpu composite"));
        }
        let out = self.acquire(width, height, "surface sink frame")?;
        let clear = match target {
            yu_gfx::pass::PassTarget::Screen => frame.clear.rgba,

            yu_gfx::pass::PassTarget::Offscreen(_) => [0; 4],
        };
        self.clear_texture(&out, clear)?;
        let mut rendered = false;
        for pass in frame.passes.iter().filter(|pass| pass.target == *target) {
            self.render_frame_pass(frame, pass, &out, &offscreens)?;
            rendered = true;
        }
        if !rendered {
            return Err(Diag::recoverable("gpu.surface_sink.frame", Boundary::Platform)
                .with_detail("the frozen frame has no pass for the target"));
        }
        self.stats.executed = self.stats.executed.saturating_add(1);
        self.stats.composites = self.stats.composites.saturating_add(1);
        Ok(out)
    }

    fn stage_composed(&mut self, texture: Rc<TexRef>, canvas: yu_gfx::SizeU32) -> Rc<FrozenSurface> {
        let surface = self.gpu_output(&texture, canvas, canvas);
        if let FrozenSurface::Asset(asset) = surface.as_ref() {
            self.resident.insert(
                asset.storage_identity(),
                ResidentTexture {
                    source: asset.weak_storage_handle(),
                    texture: Rc::downgrade(&texture),
                },
            );
        }
        self.stage_output(&surface, texture);
        surface
    }

    fn draw_fullscreen(&mut self, out: &Rc<TexRef>, program: Program, bind: &wgpu::BindGroup) -> Result<(), Diag> {
        let pipeline = self
            .pipelines
            .render(RenderKey::Program(program))
            .ok_or_else(|| Diag::fatal("gpu.surface_sink.pipeline", Boundary::Platform))?;
        let SinkShared { ctx, encoder, .. } = self;
        let encoder = encoder.get_or_insert_with(|| {
            ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu surface sink"),
            })
        });
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: &out.view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            multiview_mask: None,
            label: Some("yu-backend-wgpu surface sink fullscreen"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind, &[]);
        pass.draw(0..3, 0..1);
        Ok(())
    }

    fn text_placements(
        &self,
        draw: &yu_gfx::TextDraw,
        canvas: yu_gfx::SizeU32,
    ) -> Result<Vec<crate::core::GlyphPlacement>, Diag> {
        let placements = self
            .text
            .borrow_mut()
            .collect_glyphs_skipping_missing(draw)
            .map_err(|reason| Diag::recoverable("gpu.surface_sink.text", Boundary::Platform).with_detail(reason))?
            .0;
        Ok(placements
            .into_iter()
            .filter(|placement| {
                let fits = i64::from(placement.x) + i64::from(placement.image.width) <= i64::from(canvas.width)
                    && i64::from(placement.y) + i64::from(placement.image.height) <= i64::from(canvas.height);
                !placement.image.is_empty() && fits
            })
            .collect())
    }

    fn render_text(
        &mut self,
        base: &Rc<TexRef>,
        placements: &[crate::core::GlyphPlacement],
    ) -> Result<Rc<TexRef>, Diag> {
        let mut vertices = Vec::new();
        let (target, mut planned) = self.text_gpu.borrow_mut().build(
            &self.ctx,
            &mut self.pipelines,
            &mut self.surfaces,
            crate::wgpu::text_gpu::TextLayerInput {
                cache_key: None,
                base: Rc::clone(base),
                base_uv: [0.0, 0.0, 1.0, 1.0],
                base_filter: crate::wgpu::pipelines::FilterKind::Point,
                width: base.width,
                height: base.height,
                placements,
                vertices: &mut vertices,
            },
        )?;
        let (vertex_buffer, first_vertex) = self.write_vertices(bytemuck::cast_slice(&vertices))?;
        planned.first_vertex += first_vertex;
        let SinkShared { pipelines, encoder, .. } = self;
        let encoder = encoder.get_or_insert_with(|| {
            self.ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu surface sink"),
            })
        });
        crate::wgpu::render::encode::pass::encode_quad_draw_run(
            crate::wgpu::render::encode::pass::QuadDrawRun {
                pipelines,
                vertex_buffer: Some(&vertex_buffer),
                target_view: &target.view,
                pass: &planned,
                index: 0,
                next_load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            },
            encoder,
        )?;
        Ok(target)
    }

    fn geometry(&mut self, program: Program, bind: wgpu::BindGroup, size: yu_gfx::SizeU32) -> Result<GpuSurface, Diag> {
        if size.width == 0 || size.height == 0 {
            return Err(Diag::recoverable("gpu.surface_sink.zero_size", Boundary::Platform)
                .with_detail("a zero-size geometry result keeps the cpu kernel"));
        }
        let out = self.acquire(size.width, size.height, "surface sink geometry")?;
        self.pipelines.ensure_render(&self.ctx, RenderKey::Program(program))?;
        let SinkShared { pipelines, encoder, .. } = self;
        let encoder = encoder.get_or_insert_with(|| {
            self.ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu surface sink"),
            })
        });
        let pipeline = pipelines
            .render(RenderKey::Program(program))
            .ok_or_else(|| Diag::fatal("gpu.surface_sink.pipeline", Boundary::Platform))?;
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: &out.view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            multiview_mask: None,
            label: Some("yu-backend-wgpu surface sink geometry"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        self.stats.executed = self.stats.executed.saturating_add(1);
        let surface = self.gpu_output(&out, size, size);
        self.stage_output(&surface, out);
        Ok(GpuSurface {
            surface,
            alpha_aware: None,
        })
    }

    fn size4(
        &mut self,
        source: &Rc<FrozenSurface>,
        pixels: Option<&Texture>,
        size: yu_gfx::SizeU32,
        region: Option<[i32; 4]>,
        supersample: bool,
    ) -> Result<GpuSurface, Diag> {
        let canvas = source.canvas();
        let [left, top, right, bottom] = region.unwrap_or([0, 0, canvas.width as i32 - 1, canvas.height as i32 - 1]);
        let ratio = if supersample {
            1
        } else {
            let ratio = canvas.width / size.width.max(1);
            if ratio == 0 {
                return Err(Diag::recoverable("gpu.surface_sink.size4", Boundary::Platform)
                    .with_detail("an upscale keeps the cpu kernel"));
            }
            ratio as i32
        };
        let base = self.input_texture(source, pixels)?;
        let bind = self.pipelines.create_size4_bind_group(
            &self.ctx,
            &base.view,
            &crate::wgpu::pipelines::Size4Params {
                mode: if supersample {
                    2
                } else if ratio == 2 {
                    1
                } else {
                    0
                },
                ratio,
                left,
                top,
                dst_w: size.width as i32,
                dst_h: size.height as i32,
                region_w: right - left + 1,
                region_h: bottom - top + 1,
            },
            base.id,
        )?;
        self.geometry(Program::Size4, bind, size)
    }

    fn rotate(
        &mut self,
        source: &Rc<FrozenSurface>,
        pixels: Option<&Texture>,
        degrees: i64,
    ) -> Result<GpuSurface, Diag> {
        let canvas = source.canvas();
        let fixed = yu_gfx::surface::rotation::fixed_point(degrees, canvas.width, canvas.height).ok_or_else(|| {
            Diag::recoverable("gpu.surface_sink.rotate", Boundary::Platform).with_detail("unsupported rotation")
        })?;
        let base = self.input_texture(source, pixels)?;
        let bind = self
            .pipelines
            .create_rotate_bind_group(&self.ctx, &base.view, &fixed, base.id)?;
        self.geometry(Program::Rotate, bind, canvas)
    }

    fn gpu_output(&self, texture: &Rc<TexRef>, canvas: yu_gfx::SizeU32, display: yu_gfx::SizeU32) -> Rc<FrozenSurface> {
        Rc::new(gpu_surface_with_region(
            canvas,
            display,
            self.readable(texture),
            Some(self.readable_region(texture)),
        ))
    }

    fn readable(&self, texture: &Rc<TexRef>) -> yu_gfx::surface::composite::GpuReadback {
        let owner = Weak::clone(&self.owner);
        let readable = Rc::clone(texture);
        Rc::new(move || {
            owner.upgrade().map_or_else(
                || Err(released_diag()),
                |shared| shared.borrow_mut().read_back(&readable),
            )
        })
    }

    fn readable_region(&self, texture: &Rc<TexRef>) -> yu_gfx::surface::composite::GpuRegionRead {
        let owner = Weak::clone(&self.owner);
        let readable = Rc::clone(texture);
        Rc::new(move |region| {
            owner.upgrade().map_or_else(
                || Err(released_diag()),
                |shared| shared.borrow_mut().read_back_region(&readable, region),
            )
        })
    }

    fn read_point(&mut self) {
        if self.submit() {
            self.stats.readpoint_submits = self.stats.readpoint_submits.saturating_add(1);
        }
    }

    fn readback_encoder(&self) -> wgpu::CommandEncoder {
        self.ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("yu-backend-wgpu surface sink readback"),
        })
    }

    fn note_readback_failure(&mut self, diag: &Diag, width: u32, height: u32) {
        self.stats.readback_failures = self.stats.readback_failures.saturating_add(1);
        log::warn!(target: "yu-render", "[surface-sink] readback {width}x{height} failed: {diag}");
    }

    fn note_readback(&mut self, started: std::time::Instant, bytes: usize) {
        self.stats.readbacks = self.stats.readbacks.saturating_add(1);
        self.stats.readback_bytes = self.stats.readback_bytes.saturating_add(bytes as u64);
        self.readback_samples.push_back(started.elapsed().as_micros() as u64);
        if self.readback_samples.len() > 256 {
            self.readback_samples.pop_front();
        }
        let mut sorted: Vec<u64> = self.readback_samples.iter().copied().collect();
        sorted.sort_unstable();
        let percentile = |q: usize| {
            sorted
                .get((sorted.len().saturating_sub(1)) * q / 100)
                .copied()
                .unwrap_or(0)
        };
        self.stats.readback_p50_us = percentile(50);
        self.stats.readback_p95_us = percentile(95);
        self.stats.readback_p99_us = percentile(99);
        self.stats.readback_us = self
            .stats
            .readback_us
            .saturating_add(started.elapsed().as_micros() as u64);
    }

    fn read_back(&mut self, texture: &TexRef) -> Result<Rc<Texture>, Diag> {
        let started = std::time::Instant::now();
        self.read_point();
        let surface = match self.readback.read_now(
            &self.ctx,
            &texture.texture,
            texture.width,
            texture.height,
            self.readback_encoder(),
        ) {
            Ok(surface) => surface,
            Err(diag) => {
                self.note_readback_failure(&diag, texture.width, texture.height);
                return Err(diag);
            }
        };
        self.note_readback(started, surface.rgba.len());
        Ok(Rc::new(Texture {
            width: surface.width,
            height: surface.height,
            rgba: surface.rgba,
        }))
    }

    fn read_back_region(
        &mut self,
        texture: &TexRef,
        region: yu_gfx::surface::composite::PixelRegion,
    ) -> Result<Rc<Texture>, Diag> {
        let started = std::time::Instant::now();
        let width = region.width.min(texture.width.saturating_sub(region.x));
        let height = region.height.min(texture.height.saturating_sub(region.y));
        if width == 0 || height == 0 {
            return Err(Diag::recoverable("gpu.surface_sink.region", Boundary::Platform)
                .with_detail("the pixel block lies outside the texture"));
        }
        self.read_point();
        let surface = match self.readback.read_now_region_shared(
            &self.ctx,
            &texture.texture,
            (region.x, region.y),
            width,
            height,
            self.readback_encoder(),
        ) {
            Ok(surface) => surface,
            Err(diag) => {
                self.note_readback_failure(&diag, width, height);
                return Err(diag);
            }
        };
        self.note_readback(started, surface.rgba.len());
        Ok(Rc::new(Texture {
            width: surface.width,
            height: surface.height,
            rgba: surface.rgba.clone(),
        }))
    }

    pub fn take_produced(&mut self) -> Vec<(usize, Rc<TexRef>)> {
        self.finish_text();
        std::mem::take(&mut self.produced)
            .into_iter()
            .filter(|produced| produced.source.is_alive())
            .map(|produced| (produced.identity, produced.texture))
            .collect()
    }

    pub(crate) fn memory_bytes(&self) -> SinkMemory {
        SinkMemory {
            surfaces: self.surfaces.resident_bytes(),
            textures: self.gpu.live_bytes(),
            readback: self.readback.capacity() as usize,
            vertices: self.vertices.as_ref().map_or(0, |slot| slot.capacity as usize),
            exact: self.exact.as_ref().map_or(0, ExactComposer::live_bytes),
        }
    }

    pub fn stats(shared: &RefCell<Self>) -> SurfaceSinkStats {
        let shared = shared.borrow();
        let mut stats = shared.stats;
        stats.retired = shared.surfaces.stats().retirement_completed;
        stats.resident_bytes = shared.surfaces.resident_bytes();
        stats.input_bytes = shared.input_bytes;
        stats.peak_live_textures = shared.surfaces.peak_live();
        stats.pool_created = shared.pool_created;
        stats.pool_reused = shared.pool_reused;
        stats.cpu_fallbacks_by = shared.stats.cpu_fallbacks_by;
        stats.budget_refusals = shared.stats.budget_refusals;
        stats.resample_map_bytes = shared.resample_map_bytes;
        stats
    }

    pub(crate) fn pinned_groups(&self) -> usize {
        self.audit_groups().len()
    }

    pub(crate) fn reset(&mut self) {
        self.submit();
        self.gpu.clear_transient(&mut self.pipelines);
        self.targets.clear_snapshots(&mut self.pipelines);
        self.targets.clear_offscreen(&mut self.pipelines);
        self.surfaces.reset();
        self.readback = ReadbackCache::new();
        self.vertices = None;
        self.vertex_idle = 0;
        self.encoder = None;
        self.uploads.clear();
        self.fill_inputs.clear();
        self.input_bytes = 0;
        self.resident.clear();
        self.text_versions.clear();
        self.pipelines.clear_runtime_groups();
        self.produced.clear();
        self.pending = None;
    }

    pub(crate) fn set_surface_budget(&mut self, bytes: Option<usize>) {
        self.surfaces.set_budget(bytes);
    }

    pub(crate) fn surface_budget(&self) -> usize {
        self.surfaces.budget()
    }

    pub(crate) fn input_budget(&self) -> usize {
        self.input_budget
    }

    pub(crate) fn set_input_budget(&mut self, bytes: usize) {
        self.input_budget = bytes;
        self.evict_uploads_to_budget();
        self.readback = ReadbackCache::new();
        self.vertices = None;
        self.vertex_idle = 0;
    }

    pub(crate) fn set_text_composer(&mut self, text: Rc<RefCell<crate::core::TextComposer>>) {
        self.text = text;
    }
}

pub(crate) struct SinkHandover {
    buffer: Option<wgpu::CommandBuffer>,
    shared: Rc<RefCell<SinkShared>>,
}

impl SinkHandover {
    pub(crate) fn new(buffer: Option<wgpu::CommandBuffer>, shared: Rc<RefCell<SinkShared>>) -> Self {
        Self { buffer, shared }
    }

    pub(crate) fn take(&mut self) -> Option<wgpu::CommandBuffer> {
        self.buffer.take()
    }

    pub(crate) fn complete(&self) {
        self.shared.borrow_mut().after_external_submit();
    }
}

impl Drop for SinkHandover {
    fn drop(&mut self) {
        if let Some(buffer) = self.buffer.take() {
            self.shared.borrow_mut().submit_buffer(buffer);
        }
    }
}

#[derive(Clone, Copy)]
enum RectPaint {
    Opaque,

    Alpha,

    Color,
}

impl RectPaint {
    fn of(op: &CgactFilterOp) -> Option<(Self, i64)> {
        match op {
            CgactFilterOp::RectPaint(set) => Some((Self::Opaque, *set)),
            CgactFilterOp::RectPaint2(set) => Some((Self::Alpha, *set)),
            CgactFilterOp::RectPaint3(set) => Some((Self::Color, *set)),
            _ => None,
        }
    }

    fn alpha_aware(self, set: i64, covers_whole: bool) -> Option<bool> {
        let [_, _, _, a] = (set as u32).to_le_bytes();
        match self {
            Self::Opaque => None,
            Self::Alpha => Some(!((set & 0xff) as u8 == 255 && covers_whole)),
            Self::Color => Some(!(a == 255 && covers_whole)),
        }
    }
}

pub struct WgpuSurfaceSink {
    shared: Rc<RefCell<SinkShared>>,
}

impl WgpuSurfaceSink {
    pub(crate) fn new(
        ctx: GpuContext,
        text: Rc<RefCell<crate::core::TextComposer>>,
        text_gpu: Rc<RefCell<crate::wgpu::text_gpu::TextGpuRenderer>>,
        carry: Option<ExactCarry>,
    ) -> Result<Self, Diag> {
        let pipelines = PipelineCache::new(&ctx)?;
        let exact = carry.map(|carry| ExactComposer::new(&ctx, carry)).transpose()?;
        let shared = Rc::new_cyclic(|owner| {
            RefCell::new(SinkShared {
                ctx,
                pipelines,
                exact,
                gpu: TextureCache::new(),
                targets: TargetSet::new(),
                surfaces: LayerSurfaces::new(),
                readback: ReadbackCache::new(),
                vertices: None,
                vertex_idle: 0,
                encoder: None,
                uploads: HashMap::new(),
                fill_inputs: HashMap::new(),
                input_bytes: 0,
                input_budget: SINK_INPUT_BUDGET_BYTES,
                input_clock: 0,
                resident: HashMap::new(),
                text_versions: HashMap::new(),
                outbound: Vec::new(),
                produced: Vec::new(),
                pending: None,
                readback_samples: std::collections::VecDeque::new(),
                resample_map_bytes: 0,
                pool_created: 0,
                pool_reused: 0,
                tick: 0,
                owner: owner.clone(),
                text,
                text_gpu,
                stats: SurfaceSinkStats::default(),
            })
        });
        Ok(Self { shared })
    }

    pub fn shared(&self) -> Rc<RefCell<SinkShared>> {
        Rc::clone(&self.shared)
    }

    pub fn stats(&self) -> SurfaceSinkStats {
        SinkShared::stats(&self.shared)
    }
}

impl WgpuSurfaceSink {
    fn source_pixels(&self, surface: &Rc<FrozenSurface>) -> Result<Option<Rc<Texture>>, Diag> {
        if self.shared.borrow().resident(surface) {
            return Ok(None);
        }
        surface.read_pixels().map(Some)
    }

    fn scale(
        &mut self,
        source: &Rc<FrozenSurface>,
        dst: yu_gfx::SizeU32,
        (left, top, right, bottom): (i64, i64, i64, i64),
        linear: bool,
        hundredths: bool,
    ) -> SurfaceOutcome {
        if dst.width == 0 || dst.height == 0 || right < left || bottom < top {
            return SurfaceOutcome::Cpu;
        }
        let (dw, dh) = (dst.width, dst.height);
        let axes: Vec<i32> = if linear {
            let (l, t, r, b) = if hundredths {
                (left, top, right, bottom)
            } else {
                (left * 100, top * 100, right * 100, bottom * 100)
            };
            let mut axes = Vec::with_capacity((dw + dh) as usize * 2);
            for col in 0..dw {
                let (ix, fx) = yu_gfx::surface::scale::axis(l, r, dw, col);
                axes.extend_from_slice(&[ix as i32, fx as i32]);
            }
            for row in 0..dh {
                let (iy, fy) = yu_gfx::surface::scale::axis(t, b, dh, row);
                axes.extend_from_slice(&[iy as i32, fy as i32]);
            }
            axes
        } else {
            let width = (right - left + 1).max(1);
            let height = (bottom - top + 1).max(1);
            let step_x = (width << 16) / i64::from(dw);
            let step_y = (height << 16) / i64::from(dh);
            let mut axes = Vec::with_capacity((dw + dh) as usize * 2);
            for col in 0..dw {
                axes.extend_from_slice(&[(left + ((i64::from(col) * step_x) >> 16)) as i32, 0]);
            }
            for row in 0..dh {
                axes.extend_from_slice(&[(top + ((i64::from(row) * step_y) >> 16)) as i32, 0]);
            }
            axes
        };
        let map_mode = if linear { 2 } else { 1 };
        let Ok(pixels) = self.source_pixels(source) else {
            return SurfaceOutcome::Cpu;
        };
        match self
            .shared
            .borrow_mut()
            .resample(source, pixels.as_deref(), dst, map_mode, &axes)
        {
            Ok(outcome) => SurfaceOutcome::Gpu(outcome),
            Err(diag) => {
                log::warn!(target: "yu-render", "[surface-sink] scale falls back to the cpu kernel: {diag}");
                SurfaceOutcome::Cpu
            }
        }
    }
}

impl WgpuSurfaceSink {
    fn transform(&mut self, source: &Rc<FrozenSurface>, passes: Vec<TransformPass>) -> SurfaceOutcome {
        let Ok(pixels) = self.source_pixels(source) else {
            return SurfaceOutcome::Cpu;
        };
        match self.shared.borrow_mut().transform(source, pixels.as_deref(), &passes) {
            Ok(outcome) => SurfaceOutcome::Gpu(outcome),
            Err(diag) => {
                log::warn!(target: "yu-render", "[surface-sink] transform falls back to the cpu kernel: {diag}");
                SurfaceOutcome::Cpu
            }
        }
    }
    fn transition(&mut self, input: &[SurfaceInput], args: TransitionArgs) -> SurfaceOutcome {
        let [
            SurfaceInput::Surface(base),
            SurfaceInput::Surface(from),
            SurfaceInput::Surface(to),
            rest @ ..,
        ] = input
        else {
            return SurfaceOutcome::Cpu;
        };
        let (anchored, dx, dy, blend, blend2) = (args.anchored, args.dx, args.dy, args.blend, args.blend2);
        let mask = match (args.masked, rest) {
            (true, [SurfaceInput::Surface(mask), ..]) => Some(mask),
            (false, []) => None,
            _ => return SurfaceOutcome::Cpu,
        };
        let (Ok(base_pixels), Ok(from_pixels), Ok(to_pixels)) = (
            self.source_pixels(base),
            self.source_pixels(from),
            self.source_pixels(to),
        ) else {
            return SurfaceOutcome::Cpu;
        };
        let mask_pixels = match mask {
            Some(mask) => match self.source_pixels(mask) {
                Ok(pixels) => Some((Rc::clone(mask), pixels)),
                Err(_) => return SurfaceOutcome::Cpu,
            },
            None => None,
        };
        match self.shared.borrow_mut().transition(TransitionRequest {
            base,
            base_pixels: base_pixels.as_deref(),
            from,
            from_pixels: from_pixels.as_deref(),
            to,
            to_pixels: to_pixels.as_deref(),
            mask: mask_pixels
                .as_ref()
                .map(|(surface, pixels)| (surface, pixels.as_deref())),
            anchored,
            dx,
            dy,
            blend,
            blend2,
        }) {
            Ok(outcome) => SurfaceOutcome::Gpu(outcome),
            Err(diag) => {
                log::warn!(target: "yu-render", "[surface-sink] transition falls back to the cpu kernel: {diag}");
                SurfaceOutcome::Cpu
            }
        }
    }

    fn compose_frame(
        &mut self,
        frame: &yu_gfx::CompositorFrame,
        target: &yu_gfx::pass::PassTarget,
        fallback: &[SurfaceInput],
        region: yu_gfx::CopyRegion,
        display: yu_gfx::SizeU32,
    ) -> SurfaceOutcome {
        let mut shared = self.shared.borrow_mut();
        let composed = match shared.compose_frame(frame, target) {
            Ok(texture) => Some(texture),
            Err(diag) => {
                log::warn!(target: "yu-render", "[surface-sink] frame falls back to the composite: {diag}");
                None
            }
        };
        if let Some(composed) = composed {
            let size = yu_gfx::SizeU32 {
                width: composed.width,
                height: composed.height,
            };
            let composed = shared.stage_composed(composed, size);
            return match shared.copy_crop(&composed, None, region, display) {
                Ok(outcome) => SurfaceOutcome::Gpu(outcome),
                Err(diag) => {
                    log::warn!(target: "yu-render", "[surface-sink] frame crop falls back to the cpu kernel: {diag}");
                    SurfaceOutcome::Cpu
                }
            };
        }
        let Some(SurfaceInput::Surface(cpu)) = fallback.first() else {
            return SurfaceOutcome::Cpu;
        };
        if let FrozenSurface::Asset(asset) = cpu.as_ref()
            && let Some(spec) = asset.unmaterialized_composite_plan()
        {
            return shared_composite_crop(&mut shared, &spec, region, display);
        }
        SurfaceOutcome::Cpu
    }

    fn execute_on_gpu(&mut self, command: &SurfaceCommand, input: &[SurfaceInput]) -> SurfaceOutcome {
        let Some(SurfaceInput::Surface(source)) = input.first() else {
            return SurfaceOutcome::Cpu;
        };
        let (paint, region, alpha_rule) = match &command.op {
            SurfaceOp::Repaint { paint, region } => (*paint, region.unwrap_or((0, 0, i64::MAX, i64::MAX)), None),
            SurfaceOp::Filter {
                region: Some(region),
                op,
            } => {
                let Some((rule, set)) = RectPaint::of(op) else {
                    return SurfaceOutcome::Cpu;
                };
                let [b, g, r, a] = (set as u32).to_le_bytes();
                let paint = match rule {
                    RectPaint::Opaque => Paint::Color([r, g, b, 255]),
                    RectPaint::Alpha => Paint::Alpha(b),
                    RectPaint::Color => Paint::Color([r, g, b, a]),
                };
                (paint, *region, Some((rule, set)))
            }
            SurfaceOp::Copy { region, display } => {
                if let FrozenSurface::Asset(asset) = source.as_ref()
                    && let Some(spec) = asset.unmaterialized_composite_plan()
                {
                    return shared_composite_crop(&mut self.shared.borrow_mut(), &spec, *region, *display);
                }
                let Ok(pixels) = self.source_pixels(source) else {
                    return SurfaceOutcome::Cpu;
                };
                return match self
                    .shared
                    .borrow_mut()
                    .copy_crop(source, pixels.as_deref(), *region, *display)
                {
                    Ok(outcome) => SurfaceOutcome::Gpu(outcome),
                    Err(diag) => {
                        log::warn!(target: "yu-render", "[surface-sink] copy falls back to the cpu kernel: {diag}");
                        SurfaceOutcome::Cpu
                    }
                };
            }
            SurfaceOp::Text(draw) => {
                let canvas = source.canvas();
                if canvas.width == 0 || canvas.height == 0 {
                    return SurfaceOutcome::Cpu;
                }
                let placements = match self.shared.borrow().text_placements(draw, canvas) {
                    Ok(placements) => placements,
                    Err(diag) => {
                        log::warn!(target: "yu-render", "[surface-sink] text falls back to the cpu kernel: {diag}");
                        return SurfaceOutcome::Cpu;
                    }
                };
                if placements.is_empty() {
                    let mut shared = self.shared.borrow_mut();
                    shared.stats.executed = shared.stats.executed.saturating_add(1);
                    drop(shared);
                    return SurfaceOutcome::Gpu(GpuSurface {
                        surface: Rc::clone(source),
                        alpha_aware: None,
                    });
                }
                let Ok(pixels) = self.source_pixels(source) else {
                    return SurfaceOutcome::Cpu;
                };
                return match self
                    .shared
                    .borrow_mut()
                    .queue_text(source, pixels.as_deref(), placements)
                {
                    Ok(outcome) => SurfaceOutcome::Gpu(outcome),
                    Err(diag) => {
                        log::warn!(target: "yu-render", "[surface-sink] text falls back to the cpu kernel: {diag}");
                        SurfaceOutcome::Cpu
                    }
                };
            }
            SurfaceOp::Meido(gain) => {
                return self.transform(source, vec![([3, *gain as i32, 0, 0], [0.0; 4], [0; 4])]);
            }
            SurfaceOp::Filter { region: None, op } => {
                let Some(passes) = transform_passes(op) else {
                    return SurfaceOutcome::Cpu;
                };
                let Ok(pixels) = self.source_pixels(source) else {
                    return SurfaceOutcome::Cpu;
                };
                return match self.shared.borrow_mut().transform(source, pixels.as_deref(), &passes) {
                    Ok(outcome) => SurfaceOutcome::Gpu(outcome),
                    Err(diag) => {
                        log::warn!(target: "yu-render", "[surface-sink] filter falls back to the cpu kernel: {diag}");
                        SurfaceOutcome::Cpu
                    }
                };
            }
            SurfaceOp::Size4 {
                size,
                region,
                supersample,
            } => {
                let Ok(pixels) = self.source_pixels(source) else {
                    return SurfaceOutcome::Cpu;
                };
                return match self
                    .shared
                    .borrow_mut()
                    .size4(source, pixels.as_deref(), *size, *region, *supersample)
                {
                    Ok(outcome) => SurfaceOutcome::Gpu(outcome),
                    Err(diag) => {
                        log::warn!(target: "yu-render", "[surface-sink] size4 falls back to the cpu kernel: {diag}");
                        SurfaceOutcome::Cpu
                    }
                };
            }
            SurfaceOp::Rotation { degrees, .. } if degrees % 360 >= 0 => {
                let Ok(pixels) = self.source_pixels(source) else {
                    return SurfaceOutcome::Cpu;
                };
                return match self.shared.borrow_mut().rotate(source, pixels.as_deref(), *degrees) {
                    Ok(outcome) => SurfaceOutcome::Gpu(outcome),
                    Err(diag) => {
                        log::warn!(target: "yu-render", "[surface-sink] rotation falls back to the cpu kernel: {diag}");
                        SurfaceOutcome::Cpu
                    }
                };
            }
            SurfaceOp::Transform(transform) => {
                let mode = match transform {
                    yu_gfx::surface::PixelTransform::Reverse => 0,
                    yu_gfx::surface::PixelTransform::Horizontal => 1,
                    yu_gfx::surface::PixelTransform::Vertical => 2,
                };
                return self.transform(source, vec![([mode, 0, 0, 0], [0.0; 4], [0; 4])]);
            }
            SurfaceOp::Rotation { degrees, reuse } if degrees % 360 < 0 && !reuse => {
                let Ok(pixels) = self.source_pixels(source) else {
                    return SurfaceOutcome::Cpu;
                };
                return match self.shared.borrow_mut().fill(source, pixels.as_deref(), [0xcc; 4]) {
                    Ok(outcome) => SurfaceOutcome::Gpu(outcome),
                    Err(diag) => {
                        log::warn!(target: "yu-render", "[surface-sink] rotation falls back to the cpu kernel: {diag}");
                        SurfaceOutcome::Cpu
                    }
                };
            }
            SurfaceOp::Resize { x, y, x2, y2 } => {
                let Ok(pixels) = self.source_pixels(source) else {
                    return SurfaceOutcome::Cpu;
                };
                return match self
                    .shared
                    .borrow_mut()
                    .resize(source, pixels.as_deref(), (*x, *y, *x2, *y2))
                {
                    Ok(outcome) => SurfaceOutcome::Gpu(outcome),
                    Err(diag) => {
                        log::warn!(target: "yu-render", "[surface-sink] resize falls back to the cpu kernel: {diag}");
                        SurfaceOutcome::Cpu
                    }
                };
            }
            SurfaceOp::Transition {
                masked,
                dx,
                dy,
                blend,
                blend2,
            } => {
                return self.transition(
                    input,
                    TransitionArgs {
                        masked: *masked,
                        anchored: *masked || *dx != 0 || *dy != 0,
                        dx: *dx,
                        dy: *dy,
                        blend: *blend,
                        blend2: blend2.unwrap_or(0),
                    },
                );
            }
            SurfaceOp::Merge(blend) => {
                let [SurfaceInput::Surface(_), SurfaceInput::Surface(upper)] = input else {
                    return SurfaceOutcome::Cpu;
                };
                let (Ok(source_pixels), Ok(upper_pixels)) = (self.source_pixels(source), self.source_pixels(upper))
                else {
                    return SurfaceOutcome::Cpu;
                };
                return match self.shared.borrow_mut().merge(
                    source,
                    source_pixels.as_deref(),
                    upper,
                    upper_pixels.as_deref(),
                    *blend,
                ) {
                    Ok(outcome) => SurfaceOutcome::Gpu(outcome),
                    Err(diag) => {
                        log::warn!(target: "yu-render", "[surface-sink] merge falls back to the cpu kernel: {diag}");
                        SurfaceOutcome::Cpu
                    }
                };
            }
            SurfaceOp::ScaleHundredths { size, region } => {
                return self.scale(source, *size, (region[0], region[1], region[2], region[3]), true, true);
            }
            SurfaceOp::Scale { size, linear, region } => {
                let (left, top, right, bottom) = region.map_or_else(
                    || {
                        let canvas = source.canvas();
                        (0, 0, i64::from(canvas.width) - 1, i64::from(canvas.height) - 1)
                    },
                    |r| (i64::from(r[0]), i64::from(r[1]), i64::from(r[2]), i64::from(r[3])),
                );
                return self.scale(source, *size, (left, top, right, bottom), *linear, false);
            }
            _ => return SurfaceOutcome::Cpu,
        };
        let canvas = source.canvas();
        let covers_whole = region.0 <= 0
            && region.1 <= 0
            && region.2 >= i64::from(canvas.width) - 1
            && region.3 >= i64::from(canvas.height) - 1
            && region.2 >= region.0
            && region.3 >= region.1;
        let alpha_aware = alpha_rule.and_then(|(rule, set)| rule.alpha_aware(set, covers_whole));
        let Ok(pixels) = self.source_pixels(source) else {
            return SurfaceOutcome::Cpu;
        };
        match self
            .shared
            .borrow_mut()
            .paint(source, pixels.as_deref(), paint, region, alpha_aware)
        {
            Ok(outcome) => SurfaceOutcome::Gpu(outcome),
            Err(diag) => {
                log::warn!(target: "yu-render", "[surface-sink] paint falls back to the cpu kernel: {diag}");
                SurfaceOutcome::Cpu
            }
        }
    }
}

impl SurfaceSink for WgpuSurfaceSink {
    fn supports(&self, op: &SurfaceOp) -> bool {
        match op {
            SurfaceOp::Repaint { .. }
            | SurfaceOp::Copy { .. }
            | SurfaceOp::Merge(_)
            | SurfaceOp::Resize { .. }
            | SurfaceOp::Transform(_)
            | SurfaceOp::Transition { .. } => true,
            SurfaceOp::Size4 { size, .. } => size.width > 0 && size.height > 0,
            SurfaceOp::Rotation { degrees, .. } => degrees % 360 >= 0,
            SurfaceOp::Scale { .. } | SurfaceOp::ScaleHundredths { .. } => true,
            SurfaceOp::Filter { region: None, op } => transform_passes(op).is_some(),
            SurfaceOp::Text(_) | SurfaceOp::Meido(_) => true,
            SurfaceOp::Filter {
                region: Some(_),
                op: CgactFilterOp::RectPaint(_) | CgactFilterOp::RectPaint2(_) | CgactFilterOp::RectPaint3(_),
            } => true,
            _ => false,
        }
    }

    fn execute(&mut self, command: &SurfaceCommand, input: &[SurfaceInput]) -> SurfaceOutcome {
        let (budget_refusals_before, readback_failures_before) = {
            let shared = self.shared.borrow();
            (shared.stats.budget_refusals, shared.stats.readback_failures)
        };
        let outcome = match (&command.op, input) {
            (SurfaceOp::Copy { region, display }, [SurfaceInput::Frame(frame, target), rest @ ..]) => {
                self.compose_frame(frame, target, rest, *region, *display)
            }

            _ => self.execute_on_gpu(command, input),
        };
        if matches!(outcome, SurfaceOutcome::Cpu) {
            let frame_input = matches!(input.first(), Some(SurfaceInput::Frame(..)));
            let reason = if frame_input {
                CpuFallback::FrameComposite
            } else if !matches!(input.first(), Some(SurfaceInput::Surface(_))) {
                CpuFallback::InputShape
            } else if !self.supports(&command.op) {
                CpuFallback::UnsupportedOp
            } else {
                let shared = self.shared.borrow();
                if shared.stats.budget_refusals != budget_refusals_before
                    || shared.stats.readback_failures != readback_failures_before
                {
                    CpuFallback::Budget
                } else {
                    CpuFallback::GpuFailure
                }
            };
            let mut shared = self.shared.borrow_mut();
            shared.stats.cpu_fallbacks = shared.stats.cpu_fallbacks.saturating_add(1);
            shared.stats.cpu_fallbacks_by[reason as usize] =
                shared.stats.cpu_fallbacks_by[reason as usize].saturating_add(1);
        }
        outcome
    }

    fn published(&mut self, _command: &SurfaceCommand) {
        let mut shared = self.shared.borrow_mut();
        if let Some(output) = shared.pending.take() {
            shared.resident.insert(
                output.identity,
                ResidentTexture {
                    source: output.source.clone(),
                    texture: Rc::downgrade(&output.texture),
                },
            );
            shared.produced.push(output);
        }
    }

    fn flush(&mut self) -> bool {
        self.shared.borrow_mut().flush()
    }
}
