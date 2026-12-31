use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::rc::Weak;

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_gfx::FrozenSurface;
use yu_gfx::SurfaceCommand;
use yu_gfx::surface::Paint;
use yu_gfx::surface::Texture;
use yu_gfx::surface::cgact_filter::CgactFilterOp;
use yu_gfx::surface::command::SurfaceOp;
use yu_gfx::surface::session::GpuSurface;
use yu_gfx::surface::session::SurfaceInput;
use yu_gfx::surface::session::SurfaceOutcome;
use yu_gfx::surface::session::SurfaceSink;
use yu_gfx::surface::version::gpu_surface;

use crate::wgpu::device::GpuContext;
use crate::wgpu::frame::passes::BlitCmd;
use crate::wgpu::frame::passes::FramePlan;
use crate::wgpu::frame::passes::PaintCmd;
use crate::wgpu::frame::passes::PlannedPass;
use crate::wgpu::frame::passes::PlannedTarget;
use crate::wgpu::frame::passes::QuadRectU32;
use crate::wgpu::frame::passes::push_quad;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::pipelines::RenderKey;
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

    pub flushes: u64,

    pub readbacks: u64,

    pub upload_bytes: u64,

    pub readback_bytes: u64,
}

struct VertexSlot {
    buffer: wgpu::Buffer,

    capacity: u64,

    cursor: u64,
}

fn vertex_stride() -> u64 {
    std::mem::size_of::<crate::wgpu::textures::Vertex>() as u64
}

pub struct SinkShared {
    ctx: GpuContext,
    pipelines: PipelineCache,
    gpu: TextureCache,
    targets: TargetSet,
    surfaces: LayerSurfaces,
    readback: ReadbackCache,
    vertices: Option<VertexSlot>,
    encoder: Option<wgpu::CommandEncoder>,
    inputs: HashMap<usize, (u64, Weak<TexRef>)>,
    produced: Vec<(usize, Rc<TexRef>)>,
    pending: Option<(usize, Rc<TexRef>)>,
    tick: u64,
    owner: Weak<RefCell<SinkShared>>,

    pub stats: SurfaceSinkStats,
}

fn identity_of(surface: &FrozenSurface) -> Option<usize> {
    match surface {
        FrozenSurface::Asset(asset) => Some(asset.storage_identity()),
        FrozenSurface::Fill(_) => None,
    }
}

impl SinkShared {
    fn submit(&mut self) -> bool {
        let Some(encoder) = self.encoder.take() else {
            return false;
        };
        self.ctx.queue.submit(Some(encoder.finish()));
        self.surfaces.after_submit(&self.ctx.queue);
        true
    }

    fn flush(&mut self) -> bool {
        let submitted = self.submit();
        if let Some(slot) = self.vertices.as_mut() {
            slot.cursor = 0;
        }
        self.tick = self.tick.wrapping_add(1);
        self.surfaces.begin_frame(self.tick);
        self.inputs.retain(|_, (id, texture)| match texture.upgrade() {
            Some(_) => true,
            None => {
                self.gpu.remove(*id, &mut self.pipelines);
                false
            }
        });
        if submitted {
            self.stats.flushes = self.stats.flushes.saturating_add(1);
        }
        submitted
    }

    fn resident(&self, source: &FrozenSurface) -> bool {
        identity_of(source).is_some_and(|identity| {
            self.inputs
                .get(&identity)
                .and_then(|(_, texture)| texture.upgrade())
                .is_some()
        })
    }

    fn input_texture(&mut self, source: &FrozenSurface, pixels: Option<&Texture>) -> Result<Rc<TexRef>, Diag> {
        let Some(identity) = identity_of(source) else {
            return Err(Diag::recoverable("gpu.surface_sink.source", Boundary::Platform)
                .with_detail("only pixel-backed surfaces execute on the gpu"));
        };
        if let Some(texture) = self.inputs.get(&identity).and_then(|(_, texture)| texture.upgrade()) {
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
        self.inputs.insert(identity, (id, Rc::downgrade(&texture)));
        Ok(texture)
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
        let out = self
            .surfaces
            .acquire(&self.ctx, canvas.width, canvas.height, "surface sink paint")?;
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
        let owner = Weak::clone(&self.owner);
        let readable = Rc::clone(&out);
        let read = Rc::new(move || {
            owner
                .upgrade()
                .and_then(|shared| shared.borrow_mut().read_back(&readable))
        });
        let surface = Rc::new(gpu_surface(canvas, source.size(), read));
        self.pending = Some((identity_of(&surface).unwrap_or(0), out));
        Ok(GpuSurface { surface, alpha_aware })
    }

    fn read_back(&mut self, texture: &TexRef) -> Option<Rc<Texture>> {
        self.submit();
        let encoder = self.ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("yu-backend-wgpu surface sink readback"),
        });
        let surface = self
            .readback
            .read_now(&self.ctx, &texture.texture, texture.width, texture.height, encoder)
            .ok()?;
        self.stats.readbacks = self.stats.readbacks.saturating_add(1);
        self.stats.readback_bytes = self.stats.readback_bytes.saturating_add(surface.rgba.len() as u64);
        Some(Rc::new(Texture {
            width: surface.width,
            height: surface.height,
            rgba: surface.rgba,
        }))
    }

    pub fn take_produced(&mut self) -> Vec<(usize, Rc<TexRef>)> {
        std::mem::take(&mut self.produced)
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
    pub fn new(ctx: GpuContext) -> Result<Self, Diag> {
        let pipelines = PipelineCache::new(&ctx)?;
        let shared = Rc::new_cyclic(|owner| {
            RefCell::new(SinkShared {
                ctx,
                pipelines,
                gpu: TextureCache::new(),
                targets: TargetSet::new(),
                surfaces: LayerSurfaces::new(),
                readback: ReadbackCache::new(),
                vertices: None,
                encoder: None,
                inputs: HashMap::new(),
                produced: Vec::new(),
                pending: None,
                tick: 0,
                owner: owner.clone(),
                stats: SurfaceSinkStats::default(),
            })
        });
        Ok(Self { shared })
    }

    pub fn shared(&self) -> Rc<RefCell<SinkShared>> {
        Rc::clone(&self.shared)
    }

    pub fn stats(&self) -> SurfaceSinkStats {
        self.shared.borrow().stats
    }
}

impl SurfaceSink for WgpuSurfaceSink {
    fn execute(&mut self, command: &SurfaceCommand, input: &[SurfaceInput]) -> SurfaceOutcome {
        let [SurfaceInput::Surface(source)] = input else {
            return SurfaceOutcome::Cpu;
        };
        let (paint, region, alpha_rule) = match &command.op {
            SurfaceOp::Repaint {
                paint,
                region: Some(region),
            } => (*paint, *region, None),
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
        let pixels = if self.shared.borrow().resident(source) {
            None
        } else {
            Some(source.to_texture())
        };
        match self
            .shared
            .borrow_mut()
            .paint(source, pixels.as_ref(), paint, region, alpha_aware)
        {
            Ok(outcome) => SurfaceOutcome::Gpu(outcome),
            Err(diag) => {
                log::warn!(target: "yu-render", "[surface-sink] paint falls back to the cpu kernel: {diag}");
                SurfaceOutcome::Cpu
            }
        }
    }

    fn published(&mut self, _command: &SurfaceCommand) {
        let mut shared = self.shared.borrow_mut();
        if let Some((identity, texture)) = shared.pending.take() {
            shared
                .inputs
                .entry(identity)
                .or_insert_with(|| (texture.id, Rc::downgrade(&texture)));
            shared.produced.push((identity, texture));
        }
    }

    fn flush(&mut self) -> bool {
        self.shared.borrow_mut().flush()
    }
}
