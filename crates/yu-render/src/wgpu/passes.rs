mod planner;
pub(crate) use planner::Planner;
mod accum;
pub(crate) use accum::Accum;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use crate::core::{
    AssetIssue, RenderReport, SkippedOp, TextPaintStats, TextureStore, SOLID_BLACK_PX,
};
use yu_diag::Diag;
use yu_gfx::{
    fixed_pipeline_alpha, shader_alpha, BlendMode, Clear, CompositorFrame, CopyId, Layer, LayerId,
    Op, OpStatus, TextureRef,
};

use crate::wgpu::device::{code, GpuContext};
use crate::wgpu::pipelines::{FilterKind, PipelineCache};
use crate::wgpu::surfaces::{Contents, TexRef};
use crate::wgpu::textures::{TargetSet, TextureCache, Vertex};

fn op_trace() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("YU_OP_TRACE").is_some())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlannedTarget {
    Screen,
    Offscreen(LayerId),

    Surface(u64),

    Commands,
}

#[derive(Clone, Debug)]
pub(crate) enum DrawKind {
    Quad,

    QuadPixel,

    GroupQuad,

    TransitionPsc {
        bind_index: u32,
    },

    TransitionMaskNormal {
        bind_index: u32,
        pass: usize,
    },

    #[allow(dead_code)]
    TransitionPsd {
        bind_index: u32,
    },

    Aux {
        bind_index: u32,
        pipeline: AuxPipeline,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AuxPipeline {
    LayerMerge,

    Composite,

    Lerp,

    Transition,

    Transform,

    Resample,
}

#[derive(Clone, Debug)]
pub(crate) struct Draw {
    pub blend: BlendMode,
    pub texture_id: u64,
    pub filter: FilterKind,
    pub kind: DrawKind,
}

#[derive(Clone, Debug)]
pub(crate) struct PaintCmd {
    pub target_id: u64,

    pub alpha_only: bool,

    pub color: [u32; 4],

    pub first_vertex: u32,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct PlannedPass {
    pub target: Option<PlannedTarget>,
    pub clear: wgpu::Color,
    pub first_vertex: u32,
    pub draws: Vec<Draw>,

    pub blits: Vec<BlitCmd>,

    pub paints: Vec<PaintCmd>,

    pub clear_targets: Vec<u64>,

    pub clear_colors: Vec<(u64, [f32; 4])>,

    pub load: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct BlitCmd {
    pub label: &'static str,
    pub source_id: u64,
    pub dest_id: u64,
    pub src_origin: (u32, u32),
    pub dst_origin: (u32, u32),
    pub width: u32,
    pub height: u32,
}

#[derive(Default)]
pub(crate) struct FramePlan {
    pub passes: Vec<PlannedPass>,
    pub vertices: Vec<Vertex>,

    pub transition_bind_groups: Vec<wgpu::BindGroup>,

    #[allow(dead_code)]
    pub transition_buffers: Vec<wgpu::Buffer>,

    pub aux_bind_groups: Vec<wgpu::BindGroup>,

    pub views: std::collections::BTreeMap<u64, wgpu::TextureView>,

    pub textures: std::collections::BTreeMap<u64, wgpu::Texture>,

    pub text_jobs: Vec<crate::wgpu::text_gpu::TextGpuJob>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn note_text_diag(acc: &mut Accum, why: String) {
    if !acc.text_diags.contains(&why) {
        acc.text_diags.push(why);
        acc.text_diags.sort();
    }
}

pub(crate) fn merge_text_stats(acc: &mut Accum, stats: TextPaintStats) {
    acc.text_draws += stats.draws;
    acc.text_glyphs += stats.glyphs;
    acc.text_missing += stats.missing;
    for why in stats.diags {
        note_text_diag(acc, why);
    }
}

pub(crate) fn group_surface_size(frame: &CompositorFrame, id: &LayerId) -> (u32, u32) {
    frame
        .layers
        .iter()
        .find(|layer| &layer.id == id)
        .and_then(|layer| layer.group_size())
        .map_or((frame.viewport.width, frame.viewport.height), |size| {
            (size.width, size.height)
        })
}

pub(crate) fn status_reason(op: &Op) -> Option<&'static str> {
    match op.status() {
        OpStatus::Executable => None,
        OpStatus::Unimplemented(why) => Some(why),
    }
}

pub(crate) fn supported_blend(mode: BlendMode) -> Option<BlendMode> {
    Some(mode.engine_effective())
}

pub(crate) fn pick_filter(
    frame: &CompositorFrame,
    source_width: u32,
    source_height: u32,
    dest_width: u32,
    dest_height: u32,
) -> FilterKind {
    let mode = if dest_width > source_width || dest_height > source_height {
        frame.filter.mag
    } else {
        frame.filter.min
    };
    FilterKind::from_mode(mode)
}

fn op_kind(op: &Op) -> &'static str {
    match op {
        Op::Layer(_) => "layer",
        Op::Group(_) => "group",
        Op::Transition(_) => "transition",
        Op::Mask(_) => "mask",
        Op::Copy(_) => "copy",
        Op::Image(_) => "image",
    }
}

fn op_target(op: &Op) -> String {
    match op {
        Op::Layer(layer) => layer.id.display(),
        Op::Group(group) => group.layer.id.display(),
        Op::Transition(transition) => transition.layer.id.display(),
        Op::Mask(mask) => mask.layer.id.display(),
        Op::Copy(copy) => copy.dest.display(),
        Op::Image(image) => image.target.as_ref().unwrap_or(&image.source).display(),
    }
}

fn texture_target_bytes(op: &Op) -> Option<&[u8]> {
    match op {
        Op::Copy(copy) => Some(copy.dest.as_bytes()),
        Op::Image(image) => Some(image.target.as_ref().unwrap_or(&image.source).as_bytes()),
        _ => None,
    }
}

pub(crate) fn hash_rgba(width: u32, height: u32, rgba: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for value in [u64::from(width), u64::from(height)] {
        hash ^= value;
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    for byte in rgba {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    hash
}

pub(crate) struct SurfaceWrites<'a> {
    pub(crate) passes: &'a mut Vec<PlannedPass>,
    pub(crate) vertices: &'a mut Vec<Vertex>,
    pub(crate) aux: &'a mut Vec<wgpu::BindGroup>,

    pub(crate) transition: &'a mut Vec<wgpu::BindGroup>,
    pub(crate) transition_buffers: &'a mut Vec<wgpu::Buffer>,
    pub(crate) views: &'a mut std::collections::BTreeMap<u64, wgpu::TextureView>,
    pub(crate) textures: &'a mut std::collections::BTreeMap<u64, wgpu::Texture>,
    pub(crate) keepalive: &'a mut std::collections::BTreeMap<u64, std::rc::Rc<TexRef>>,
}

impl SurfaceWrites<'_> {
    pub(crate) fn remember(&mut self, tex: &std::rc::Rc<TexRef>) {
        self.views.insert(tex.id, tex.view.clone());
        self.textures.insert(tex.id, tex.texture.clone());
        self.keepalive.insert(tex.id, tex.clone());
    }

    pub(crate) fn fullscreen(
        &mut self,
        target: &std::rc::Rc<TexRef>,
        bind: wgpu::BindGroup,
        pipeline: AuxPipeline,
    ) {
        self.remember(target);
        let index = self.aux.len() as u32;
        self.aux.push(bind);
        let mut pass = PlannedPass {
            target: Some(PlannedTarget::Surface(target.id)),
            load: true,
            ..PlannedPass::default()
        };
        pass.draws.push(Draw {
            blend: BlendMode::Normal,
            texture_id: target.id,
            filter: FilterKind::Point,
            kind: DrawKind::Aux {
                bind_index: index,
                pipeline,
            },
        });
        self.passes.push(pass);
    }
}

pub(crate) fn push_quad_uv(
    vertices: &mut Vec<Vertex>,
    dst_width: u32,
    dst_height: u32,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    alpha: f32,
    uv: [f32; 4],
) {
    let (x, width, uv) = if width < 0.0 {
        (x + width, -width, [uv[2], uv[1], uv[0], uv[3]])
    } else {
        (x, width, uv)
    };
    let (y, height, uv) = if height < 0.0 {
        (y + height, -height, [uv[0], uv[3], uv[2], uv[1]])
    } else {
        (y, height, uv)
    };
    if width == 0.0 || height == 0.0 {
        return;
    }
    let target_w = f64::from(dst_width);
    let target_h = f64::from(dst_height);
    let left = 2.0 * x / target_w - 1.0;
    let right = 2.0 * (x + width) / target_w - 1.0;
    let top = 1.0 - 2.0 * y / target_h;
    let bottom = 1.0 - 2.0 * (y + height) / target_h;
    let (left, right) = (left as f32, right as f32);
    let (top, bottom) = (top as f32, bottom as f32);
    let [u0, v0, u1, v1] = uv;

    let tl = Vertex {
        position: [left, top],
        uv: [u0, v0],
        alpha,
    };
    let tr = Vertex {
        position: [right, top],
        uv: [u1, v0],
        alpha,
    };
    let bl = Vertex {
        position: [left, bottom],
        uv: [u0, v1],
        alpha,
    };
    let br = Vertex {
        position: [right, bottom],
        uv: [u1, v1],
        alpha,
    };
    vertices.extend_from_slice(&[tl, tr, bl, tr, br, bl]);
}

pub(crate) fn view_by_id<'a>(
    gpu: &'a TextureCache,
    targets: &'a TargetSet,
    id: u64,
) -> Option<&'a wgpu::TextureView> {
    if let Some(texture) = gpu.get(id) {
        return Some(&texture.view);
    }
    targets.view_by_id(id)
}

pub(crate) fn push_quad(
    vertices: &mut Vec<Vertex>,
    dst_width: u32,
    dst_height: u32,
    x: f64,
    y: f64,
    width: u32,
    height: u32,
    alpha: f32,
) {
    let target_w = f64::from(dst_width);
    let target_h = f64::from(dst_height);
    let left = 2.0 * x / target_w - 1.0;
    let right = 2.0 * (x + f64::from(width)) / target_w - 1.0;
    let top = 1.0 - 2.0 * y / target_h;
    let bottom = 1.0 - 2.0 * (y + f64::from(height)) / target_h;
    let (left, right) = (left as f32, right as f32);
    let (top, bottom) = (top as f32, bottom as f32);

    let tl = Vertex {
        position: [left, top],
        uv: [0.0, 0.0],
        alpha,
    };
    let tr = Vertex {
        position: [right, top],
        uv: [1.0, 0.0],
        alpha,
    };
    let bl = Vertex {
        position: [left, bottom],
        uv: [0.0, 1.0],
        alpha,
    };
    let br = Vertex {
        position: [right, bottom],
        uv: [1.0, 1.0],
        alpha,
    };
    vertices.extend_from_slice(&[tl, tr, bl, tr, br, bl]);
}

pub(crate) fn clear_color(clear: Clear) -> wgpu::Color {
    wgpu::Color {
        r: f64::from(clear.rgba[0]) / 255.0,
        g: f64::from(clear.rgba[1]) / 255.0,
        b: f64::from(clear.rgba[2]) / 255.0,
        a: f64::from(clear.rgba[3]) / 255.0,
    }
}

pub(crate) fn live_snapshots(
    frame: &CompositorFrame,
    materialized: &BTreeSet<CopyId>,
) -> BTreeSet<CopyId> {
    let mut live = BTreeSet::new();
    for layer in &frame.layers {
        if let TextureRef::Snapshot(id) = &layer.texture {
            live.insert(*id);
        }
    }

    let mut copy_sources: rustc_hash::FxHashMap<CopyId, Vec<CopyId>> =
        rustc_hash::FxHashMap::default();
    for pass in &frame.passes {
        for op in &pass.ops {
            let Op::Copy(copy) = op else { continue };
            live.insert(copy.id);
            if let Some(TextureRef::Snapshot(id)) = &copy.source_texture {
                live.insert(*id);
                copy_sources.entry(copy.id).or_default().push(*id);
            }
        }
    }

    for id in frame.screen_snapshots.keys() {
        live.insert(*id);
    }
    let mut pending: Vec<CopyId> = live.iter().copied().collect();
    while let Some(id) = pending.pop() {
        if !materialized.contains(&id) {
            if let Some(snapshot) = frame.screen_snapshots.get(&id) {
                for texture in &snapshot.snapshot_textures {
                    if live.insert(*texture) {
                        pending.push(*texture);
                    }
                }
            }
        }

        if let Some(sources) = copy_sources.get(&id) {
            for src in sources {
                if live.insert(*src) {
                    pending.push(*src);
                }
            }
        }
    }
    live
}
