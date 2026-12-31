mod accum;
mod planner;
mod quads;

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
use yu_gfx::LayerId;
use yu_gfx::TextureRef;

use crate::core::TextPaintStats;
use crate::core::report::op_kind;
use crate::core::report::op_target;
use crate::core::report::status_reason;
use crate::wgpu::pipelines::FilterKind;
use crate::wgpu::textures::Vertex;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PlannedTarget {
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
