mod accum;
mod planner;
mod quads;

use std::collections::BTreeSet;

pub(crate) use accum::Accum;
pub(crate) use planner::Planner;
pub(crate) use quads::QuadRectF;
pub(crate) use quads::QuadRectU32;
pub(crate) use quads::SurfaceWrites;
pub(crate) use quads::clear_color;
pub(crate) use quads::push_quad;
pub(crate) use quads::push_quad_uv;
pub(crate) use quads::view_by_id;
use yu_gfx::BlendMode;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;
use yu_gfx::LayerId;
use yu_gfx::Op;
use yu_gfx::TextureRef;
use yu_shader::plan::Program;

use crate::core::TextPaintStats;
use crate::core::report::op_kind;
use crate::core::report::op_target;
use crate::core::report::status_reason;
use crate::core::report::texture_target_bytes;
use crate::wgpu::pipelines::FilterKind;
use crate::wgpu::textures::Vertex;

pub(crate) fn frame_reads_screen(frame: &CompositorFrame) -> bool {
    if !frame.screen_snapshots.is_empty() || frame_needs_cpu_backbuffer(frame) {
        return true;
    }
    frame
        .passes
        .iter()
        .flat_map(|pass| &pass.ops)
        .any(|op| matches!(op, Op::Copy(copy) if matches!(copy.source, yu_gfx::CopySource::Screen(_))))
}

fn frame_needs_cpu_backbuffer(frame: &CompositorFrame) -> bool {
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
    GroupQuad,
    Glyph { over: bool },
    GlyphMask { over: bool, tint: [u8; 3] },
    Aux { bind_index: u32, pipeline: AuxPipeline },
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

impl AuxPipeline {
    pub(crate) const fn program(self) -> Program {
        match self {
            Self::LayerMerge => Program::Merge,
            Self::Composite => Program::Composite,
            Self::Lerp => Program::Lerp,
            Self::Transition => Program::Transition,
            Self::Transform => Program::Transform,
            Self::Resample => Program::Resample,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ExactDrawParams {
    pub src_key: u64,
    pub src_view: wgpu::TextureView,
    pub layer_a: i16,
    pub pixel_alpha: bool,
    pub mode_code: u8,
    pub t: i32,
    pub ta: i32,
    pub mask_tex_id: Option<u64>,
    pub mask_size: (u32, u32),
    pub mask_flags: u32,
    pub linear_filter: bool,
    pub x: f64,
    pub y: f64,
    pub draw_w: f64,
    pub draw_h: f64,
    pub src_size: (u32, u32),
    pub uv: [f32; 4],
    pub clip_x0: i32,
    pub clip_y0: i32,
    pub clip_w: u32,
    pub clip_h: u32,
}

#[derive(Clone, Debug)]
pub(crate) struct Draw {
    pub blend: BlendMode,
    pub pixel_alpha: bool,
    pub constant_blend: bool,
    pub alpha: f32,
    pub texture_id: u64,
    pub filter: FilterKind,
    pub kind: DrawKind,
    pub exact: Option<ExactDrawParams>,
    pub sig: Option<u64>,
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
    pub batch_exact: Vec<crate::wgpu::exact_compose::ExactBatchItem>,
    pub blits: Vec<BlitCmd>,
    pub paints: Vec<PaintCmd>,
    pub clear_targets: Vec<u64>,
    pub clear_colors: Vec<(u64, [f32; 4])>,
    pub load: bool,
    pub prefix: usize,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ScreenContent {
    pub target: u64,
    pub clear: yu_gfx::Clear,
    pub sigs: Vec<Option<u64>>,
}

pub(crate) struct ScreenContentInput<'a> {
    pub previous: Option<&'a ScreenContent>,
    pub pending: &'a mut Option<ScreenContent>,
    pub reuse: bool,
}

#[derive(Default)]
pub(crate) struct FramePlan {
    pub passes: Vec<PlannedPass>,
    pub vertices: Vec<Vertex>,
    pub aux_bind_groups: Vec<wgpu::BindGroup>,
    pub views: rustc_hash::FxHashMap<u64, wgpu::TextureView>,
    pub textures: rustc_hash::FxHashMap<u64, wgpu::Texture>,
}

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
        if !materialized.contains(&id)
            && let Some(snapshot) = frame.screen_snapshots.get(&id)
        {
            for texture in &snapshot.snapshot_textures {
                if live.insert(*texture) {
                    pending.push(*texture);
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
