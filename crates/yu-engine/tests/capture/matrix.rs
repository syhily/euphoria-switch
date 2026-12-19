use std::rc::Rc;
use std::sync::Arc;

use yu_gfx::CompositorFrame;
use yu_gfx::GfxState;
use yu_gfx::LayerCapture;
use yu_gfx::SizeU32;
use yu_gfx::TextureRef;
use yu_render::soft::SoftRenderer;
use yu_render::soft::Surface;
use yu_render::soft::TextureStore;
use yu_vfs::SharedMem;
mod affine;
mod blend;
mod campaign;
mod cases_composite;
mod cases_copy;
mod cases_deferred;
mod cases_mask;
mod cases_nested;
mod cases_reads;
mod cases_screen;
mod cold_sheet;
mod exhaustive;
mod fixtures;
mod generate_steps;
mod legal_steps;
mod merge;
mod mix_source;
mod model;
mod region;
mod rng;
mod run_stream;
mod runner;
mod seeds;
mod sequences;
mod soak;
mod step;
mod step_event;
mod text;
mod transition;
mod vm_text;

use fixtures::PanelChild;
use step::send_step;
use yu_render::core::RenderReport;
use yu_render::wgpu::WgpuRenderer;

use super::glyph_helpers::INK;
use super::glyph_helpers::OTHER;
use super::glyph_helpers::PAPER;
use super::glyph_helpers::cold_glyph_source;
use super::glyph_helpers::cold_sheet_source;
use super::resident_copy::NoLookup;
use super::*;

const SIZES: [(usize, usize); 3] = [(3, 3), (4, 4), (7, 5)];
const NAMES: [&[u8]; 4] = [b"A", b"B", b"C", b"D"];
type Rect = [i64; 4];

#[derive(Clone, Copy, Debug)]
enum Change {
    H,
    V,
    Invert,
    Paint(u8, u32, Option<Rect>),
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Create(usize),
    Canvas(usize, (usize, usize)),
    Text(usize, u8, i64, i64),
    PageClear(usize),
    GroupText(u8),
    GroupBitmap,
    TransitionMask(u32),
    Transition(bool, i64, i64),
    GroupTransition(bool, i64, i64),
    BitmapAtlas(u32),
    ColdBitmapAtlas(u32),
    ColdCellCopy(usize, bool, Rect),
    ColdFullCopy(usize, bool),
    BitmapTint(u32),
    CellTint(usize, u32),
    CellDraw(usize, usize, bool, i64, i64),
    BitmapDraw(usize, i64, i64, bool),
    BitmapEnd,
    Child(usize, i64, i64, i64, bool),
    Tint(usize, u32),
    GroupCopy(usize, bool, Option<Rect>),
    Picture {
        screen: bool,
        rgb: u32,
        x: i64,
        y: i64,
        z: i64,
    },
    NestedImage(bool, u32, i64, i64),
    PlaceGroup(bool, i64, i64, i64, bool),
    AffinePicture(bool, i64, i64),
    GroupAlpha(bool, i64),
    Mode(bool, i64),
    DropNested,
    FreezePicture(bool, Option<Rect>),
    ShowPicture(bool, bool),
    TintPicture(bool, u32),
    ScreenTile(i64, i64),
    ScreenCopy(bool),
    ScreenCopyRegion(bool, Rect),
    DropGroup,
    End(usize),
    Show(usize, bool),
    Alpha(usize, i64),
    Merge(usize, usize, bool, i64, i64),
    Mask(usize, usize),
    Copy(usize, usize, bool, Option<Rect>),
    Modify(usize, Change),
    Priority(usize, u8),
    Rotate(usize, i64),
    Scale(usize, (usize, usize), bool, Option<Rect>),
    Scale4(usize, (usize, usize), Option<Rect>),
    ScaleTo(usize, usize, (usize, usize), bool, Option<Rect>),
    Swap(usize, usize),
    Render,
}

use Change::*;
use Step::*;

#[derive(Clone)]
struct Model {
    w: usize,
    h: usize,
    asset_seeds: [u64; 4],
    layers: [Option<Vec<u8>>; 4],
    sizes: [(usize, usize); 4],
    scale_bases: [Option<(Vec<u8>, (usize, usize))>; 4],
    visible: [bool; 4],
    pending_visible: [bool; 4],
    pending_visible_dirty: [bool; 4],
    alpha: [i64; 4],
    pending_alpha: [i64; 4],
    pending_alpha_dirty: [bool; 4],
    children: [Option<PanelChild>; 2],
    tile: Option<(i64, i64)>,
    nested: Option<(bool, [[u8; 4]; 4])>,
    scale: (i64, i64),
    linear: bool,
    group_alpha: i64,
    mode: i64,
    cropped: bool,
    transition: Option<(i64, i64)>,
    mask: Option<[[u8; 4]; 4]>,
    screen_group: Option<PanelChild>,
    z: [i64; 4],
    created: [u64; 4],
    pos: [(i64, i64); 4],
    alpha_aware: [bool; 4],
    asset_alpha: [Option<bool>; 4],
    clock: u64,
    group_created: u64,
    bitmap: Option<[[u8; 4]; 4]>,
    pending_bitmap: Option<u32>,
    tinted: bool,
}
mod all_ordered_pairs_and_triples_tests;
mod campaigns_never_reassign_tests;
mod empty_canvas_composites_opaque_tests;
mod empty_multiply_group_does_not_tests;
mod explore_tests;
mod vm_variable_text_tests;
