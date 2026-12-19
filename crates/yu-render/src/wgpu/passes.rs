mod accum;
mod planner;
mod quads;

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::rc::Rc;

pub(crate) use accum::Accum;
pub(crate) use planner::Planner;
pub(crate) use quads::SurfaceWrites;
pub(crate) use quads::clear_color;
pub(crate) use quads::push_quad;
pub(crate) use quads::push_quad_uv;
pub(crate) use quads::view_by_id;
use yu_diag::Diag;
use yu_gfx::BlendMode;
use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::Op;
use yu_gfx::OpStatus;
use yu_gfx::TextureRef;
use yu_gfx::fixed_pipeline_alpha;
use yu_gfx::shader_alpha;

use crate::core::AssetIssue;
use crate::core::RenderReport;
use crate::core::SOLID_BLACK_PX;
use crate::core::SkippedOp;
use crate::core::TextPaintStats;
use crate::core::TextureStore;
use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::pipelines::FilterKind;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;
use crate::wgpu::textures::Vertex;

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

pub(crate) fn live_snapshots(frame: &CompositorFrame, materialized: &BTreeSet<CopyId>) -> BTreeSet<CopyId> {
    let mut live = BTreeSet::new();
    for layer in &frame.layers {
        if let TextureRef::Snapshot(id) = &layer.texture {
            live.insert(*id);
        }
    }

    let mut copy_sources: rustc_hash::FxHashMap<CopyId, Vec<CopyId>> = rustc_hash::FxHashMap::default();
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
