mod compositor_frame;
mod filter;

use std::collections::BTreeMap;
use std::rc::Rc;

pub use compositor_frame::CompositorFrame;
pub use filter::FilterMode;
pub use filter::FilterSource;
pub use filter::MipFilter;
pub use filter::TextureFilter;

use crate::layer::ImageFormat;
use crate::layer::Layer;
use crate::layer::LayerId;
use crate::layer::SizeU32;
pub use crate::pass::Clear;
pub use crate::pass::ClearSource;
use crate::pass::Pass;
use crate::text::TextDraw;
use crate::text::TextLayoutFrame;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
}

impl Viewport {
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorSpace {
    GammaEncodedSrgb8,
}

impl ColorSpace {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::GammaEncodedSrgb8 => "gamma_encoded_srgb8",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowState {
    pub number: u8,

    pub layer_set: Option<LayerId>,

    pub visible: bool,

    pub alpha: i16,
    pub x: i64,
    pub y: i64,

    pub size: Option<SizeU32>,

    pub z: i64,

    pub outer_size: Option<SizeU32>,

    pub display_no: i64,

    pub fullscreen: i64,

    pub fullscreen_button: i64,

    pub minimized: bool,
    pub minimize: i64,

    pub close_mode: i64,

    pub max_mode: i64,

    pub min_mode: i64,

    pub maximized: bool,
    pub resize_enabled: i64,
    pub menu_id: Vec<u8>,
    pub minimize_req: Option<i64>,
    pub maximize_req: Option<bool>,
    pub client_resize_req: Option<(Option<u32>, Option<u32>)>,
    pub pos_req: Option<(i64, i64)>,
    pub focus_req: bool,
    pub flash_req: Option<(i64, i64)>,
    pub caption: Vec<u8>,
}

impl WindowState {
    pub fn new(number: u8, layer_set: Option<LayerId>) -> Self {
        Self {
            number,
            layer_set,
            visible: true,
            alpha: 256,
            x: 0,
            y: 0,
            size: None,
            z: 0,
            outer_size: None,
            display_no: 0,
            fullscreen: 0,
            fullscreen_button: 0,
            minimized: false,
            minimize: 0,
            close_mode: 1,
            max_mode: if number == 0 { 1 } else { 0 },
            min_mode: 1,
            maximized: false,
            resize_enabled: if number == 0 { 1 } else { 0 },
            menu_id: Vec::new(),
            minimize_req: None,
            maximize_req: None,
            client_resize_req: None,
            pos_req: None,
            focus_req: false,
            flash_req: None,
            caption: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrozenFill {
    pub(crate) source_file: Option<std::rc::Rc<[u8]>>,
    pub canvas: SizeU32,
    pub covered: SizeU32,
    pub display: SizeU32,
    pub rgba: [u8; 4],
    pub padding: [u8; 4],
}

impl FrozenFill {
    pub(crate) fn new(canvas: SizeU32, rgba: [u8; 4]) -> Option<Self> {
        let pixels = u64::from(canvas.width) * u64::from(canvas.height);
        (1..=128 * 1024 * 1024 / 4).contains(&pixels).then_some(Self {
            canvas,
            covered: canvas,
            source_file: None,
            display: canvas,
            rgba,
            padding: [0; 4],
        })
    }

    pub(crate) fn empty_file_canvas(canvas: SizeU32) -> Option<Self> {
        let pixels = u64::from(canvas.width) * u64::from(canvas.height);
        (2..=128 * 1024 * 1024 / 4).contains(&pixels).then_some(Self {
            canvas,
            covered: SizeU32 { width: 1, height: 1 },
            source_file: None,
            display: canvas,
            rgba: [128, 128, 128, 0],
            padding: [0, 0, 0, 255],
        })
    }

    pub(crate) fn crop(mut self, region: crate::CopyRegion, display: SizeU32) -> Self {
        let (x, y, x2, y2) = region.resolve(self.canvas.width, self.canvas.height);
        self.canvas = display;
        self.display = display;
        self.covered.width = crate::surface::clip_axis(x, x2, self.covered.width).1;
        self.covered.height = crate::surface::clip_axis(y, y2, self.covered.height).1;
        if self.covered.width == 0 || self.covered.height == 0 {
            self.covered = self.canvas;
            self.rgba = [0; 4];
            self.padding = [0; 4];
        }
        self
    }
}

#[inline]
fn layers_same(a: &[Rc<Layer>], b: &[Rc<Layer>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| Rc::ptr_eq(x, y) || x == y)
}

#[inline]
fn op_same(a: &crate::op::Op, b: &crate::op::Op) -> bool {
    match (a, b) {
        (crate::op::Op::Layer(x), crate::op::Op::Layer(y)) => Rc::ptr_eq(x, y) || x == y,
        (crate::op::Op::Group(x), crate::op::Op::Group(y)) => {
            (Rc::ptr_eq(&x.layer, &y.layer) || x.layer == y.layer) && x.offscreen == y.offscreen
        }
        _ => a == b,
    }
}

fn passes_same(a: &[Pass], b: &[Pass]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.target == y.target
                && x.clear == y.clear
                && x.ops.len() == y.ops.len()
                && x.ops.iter().zip(&y.ops).all(|(ox, oy)| op_same(ox, oy))
        })
}

fn snapshots_same(
    a: &BTreeMap<crate::layer::CopyId, Rc<ScreenSnapshot>>,
    b: &BTreeMap<crate::layer::CopyId, Rc<ScreenSnapshot>>,
) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|((ka, va), (kb, vb))| ka == kb && (Rc::ptr_eq(va, vb) || va == vb))
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScreenSnapshot {
    pub layers: Vec<Rc<Layer>>,

    pub passes: Vec<Pass>,

    pub text_draws: std::sync::Arc<[TextDraw]>,

    pub text_revisions: BTreeMap<LayerId, u64>,

    pub text_layout: Option<TextLayoutFrame>,

    pub snapshot_textures: std::collections::BTreeSet<crate::layer::CopyId>,

    pub layer_ids: std::collections::BTreeSet<LayerId>,

    pub contract_key: u64,

    pub frame: u64,
}

impl ScreenSnapshot {
    pub fn replay_layers(&self) -> Vec<Rc<Layer>> {
        let referenced: rustc_hash::FxHashSet<_> = self.layer_ids.iter().collect();
        let mut layers = Vec::with_capacity(referenced.len());
        layers.extend(
            self.layers
                .iter()
                .filter(|layer| referenced.contains(&layer.id))
                .cloned(),
        );
        layers.sort_unstable_by(|a, b| (a.z, a.seq, &a.id).cmp(&(b.z, b.seq, &b.id)));
        layers
    }
}

pub fn default_probe_order() -> Vec<ImageFormat> {
    vec![
        ImageFormat::from_code(1),
        ImageFormat::from_code(2),
        ImageFormat::from_code(3),
        ImageFormat::from_code(4),
    ]
}

pub fn probe_order_from_codes(codes: &[u8; 8]) -> Vec<ImageFormat> {
    codes
        .iter()
        .copied()
        .take_while(|&c| c != 0)
        .map(ImageFormat::from_code)
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrayState {
    pub enabled: bool,
    pub name: Vec<u8>,
    pub icon_id: Vec<u8>,
    pub menu_id: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuItemInfo {
    pub id: Vec<u8>,
    pub name: Vec<u8>,
    pub z: i64,
    pub enabled: bool,
    pub check: bool,
    pub code: i64,
    pub is_separator: bool,
    pub has_children: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WindowHostState {
    pub minimized: Option<bool>,
    pub maximized: Option<bool>,
    pub fullscreen: Option<i64>,
    pub caption: Option<Vec<u8>>,
    pub active: Option<bool>,
    pub client_size: Option<SizeU32>,
    pub pos: Option<(i64, i64)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub fn fit_viewport_rect(out_w: f64, out_h: f64, game_w: f64, game_h: f64) -> ViewportRect {
    let out_w = out_w.max(1.0);
    let out_h = out_h.max(1.0);
    let game_w = game_w.max(1.0);
    let game_h = game_h.max(1.0);
    let scale = (out_w / game_w).min(out_h / game_h);
    let width = game_w * scale;
    let height = game_h * scale;
    ViewportRect {
        x: (out_w - width) * 0.5,
        y: (out_h - height) * 0.5,
        width,
        height,
    }
}
