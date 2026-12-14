use std::collections::BTreeMap;
use std::sync::Arc;

use crate::error::FrameDiag;
use crate::layer::{ImageFormat, Layer, LayerId, SizeU32};
use crate::pass::Pass;
use crate::text::{TextDraw, TextLayoutFrame, TextRun};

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
pub struct Clear {
    pub rgba: [u8; 4],
    pub source: ClearSource,
}

impl Clear {
    pub const fn default_black() -> Self {
        Self {
            rgba: [0, 0, 0, 255],
            source: ClearSource::EngineDefaultBlack,
        }
    }

    pub const fn explicit(rgba: [u8; 4]) -> Self {
        Self {
            rgba,
            source: ClearSource::Explicit,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearSource {
    EngineDefaultBlack,

    Explicit,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterMode {
    Point,
    Linear,
    Anisotropic,
}

impl FilterMode {
    pub fn from_code(code: u8) -> Option<Self> {
        Some(match code {
            0 => Self::Point,
            1 => Self::Linear,
            2 => Self::Anisotropic,
            _ => return None,
        })
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Point => "point",
            Self::Linear => "linear",
            Self::Anisotropic => "anisotropic",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MipFilter {
    None,
    Point,
    Linear,
    Anisotropic,
}

impl MipFilter {
    pub fn from_code(code: i8) -> Option<Self> {
        Some(match code {
            -1 => Self::None,
            0 => Self::Point,
            1 => Self::Linear,
            2 => Self::Anisotropic,
            _ => return None,
        })
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Point => "point",
            Self::Linear => "linear",
            Self::Anisotropic => "anisotropic",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterSource {
    EngineSettings,

    Placeholder,
}

impl FilterSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::EngineSettings => "engine_settings",
            Self::Placeholder => "placeholder",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureFilter {
    pub mag: FilterMode,
    pub min: FilterMode,
    pub mip: MipFilter,
    pub source: FilterSource,
}

impl TextureFilter {
    pub const fn engine_settings(mag: FilterMode, min: FilterMode, mip: MipFilter) -> Self {
        Self {
            mag,
            min,
            mip,
            source: FilterSource::EngineSettings,
        }
    }

    pub const fn unknown() -> Self {
        Self {
            mag: FilterMode::Point,
            min: FilterMode::Point,
            mip: MipFilter::None,
            source: FilterSource::Placeholder,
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

    pub close_mode: i64,

    pub max_mode: i64,

    pub min_mode: i64,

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
            close_mode: 1,
            max_mode: if number == 0 { 1 } else { 0 },
            min_mode: 1,
            caption: Vec::new(),
        }
    }
}

/// A top-left colour rectangle with uniform padding.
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
        (1..=128 * 1024 * 1024 / 4)
            .contains(&pixels)
            .then_some(Self {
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
        (2..=128 * 1024 * 1024 / 4)
            .contains(&pixels)
            .then_some(Self {
                canvas,
                covered: SizeU32 {
                    width: 1,
                    height: 1,
                },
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

#[derive(Clone, Debug, PartialEq)]
pub struct CompositorFrame {
    pub frame: u64,
    pub viewport: Viewport,

    pub dx_mode: u32,
    pub clear: Clear,
    pub color_space: ColorSpace,
    pub filter: TextureFilter,

    pub image_probe_order: Vec<ImageFormat>,

    pub windows: Vec<WindowState>,

    pub layers: Vec<Arc<Layer>>,

    pub active_layers: Option<Vec<Arc<Layer>>>,

    pub passes: Vec<Pass>,

    pub image_prefixes: BTreeMap<LayerId, u64>,

    pub text: Vec<TextRun>,

    pub text_layout: Option<TextLayoutFrame>,

    pub text_draws: std::sync::Arc<[TextDraw]>,

    pub text_revisions: BTreeMap<LayerId, u64>,

    pub diagnostics: Vec<FrameDiag>,

    pub frozen_pixels: BTreeMap<crate::layer::CopyId, crate::FrozenSurface>,
    pub screen_snapshots: BTreeMap<crate::layer::CopyId, std::sync::Arc<ScreenSnapshot>>,
}

impl CompositorFrame {
    pub fn same_output(&self, other: &Self) -> bool {
        self.viewport == other.viewport
            && self.dx_mode == other.dx_mode
            && self.clear == other.clear
            && self.color_space == other.color_space
            && self.filter == other.filter
            && self.image_probe_order == other.image_probe_order
            && self.windows == other.windows
            && layers_same(&self.layers, &other.layers)
            && match (&self.active_layers, &other.active_layers) {
                (Some(a), Some(b)) => layers_same(a, b),
                (None, None) => true,
                _ => false,
            }
            && passes_same(&self.passes, &other.passes)
            && self.image_prefixes == other.image_prefixes
            && self.text == other.text
            && self.text_layout == other.text_layout
            && (Arc::ptr_eq(&self.text_draws, &other.text_draws)
                || self.text_draws == other.text_draws)
            && self.text_revisions == other.text_revisions
            && self.frozen_pixels == other.frozen_pixels
            && snapshots_same(&self.screen_snapshots, &other.screen_snapshots)
    }
}

#[inline]
fn layers_same(a: &[Arc<Layer>], b: &[Arc<Layer>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| Arc::ptr_eq(x, y) || x == y)
}

#[inline]
fn op_same(a: &crate::op::Op, b: &crate::op::Op) -> bool {
    match (a, b) {
        (crate::op::Op::Layer(x), crate::op::Op::Layer(y)) => Arc::ptr_eq(x, y) || x == y,
        (crate::op::Op::Group(x), crate::op::Op::Group(y)) => {
            (Arc::ptr_eq(&x.layer, &y.layer) || x.layer == y.layer) && x.offscreen == y.offscreen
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
    a: &BTreeMap<crate::layer::CopyId, Arc<ScreenSnapshot>>,
    b: &BTreeMap<crate::layer::CopyId, Arc<ScreenSnapshot>>,
) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|((ka, va), (kb, vb))| ka == kb && (Arc::ptr_eq(va, vb) || va == vb))
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScreenSnapshot {
    /// Includes hidden sources for later image commands. Use `replay_layers` for draw order.
    pub layers: Vec<Arc<Layer>>,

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
    pub fn replay_layers(&self) -> Vec<Arc<Layer>> {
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

impl CompositorFrame {
    pub fn new(frame: u64, viewport: Viewport) -> Self {
        Self {
            frame,
            viewport,
            dx_mode: 0,
            clear: Clear::default_black(),
            color_space: ColorSpace::GammaEncodedSrgb8,
            filter: TextureFilter::unknown(),
            image_probe_order: default_probe_order(),
            windows: Vec::new(),
            layers: Vec::new(),
            active_layers: None,
            passes: Vec::new(),
            image_prefixes: BTreeMap::new(),
            text: Vec::new(),
            text_layout: None,
            text_draws: std::sync::Arc::from(Vec::new()),
            text_revisions: BTreeMap::new(),
            diagnostics: Vec::new(),
            frozen_pixels: BTreeMap::new(),
            screen_snapshots: BTreeMap::new(),
        }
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

pub fn probe_order_from_codes_v500(codes: &[u8; 8]) -> Vec<ImageFormat> {
    codes
        .iter()
        .copied()
        .take_while(|&c| c != 0)
        .map(ImageFormat::from_code_v500)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v500_probe_order_maps_code_five_to_ydg() {
        let order = probe_order_from_codes_v500(&[5, 1, 2, 6, 7, 8, 9, 3]);
        assert_eq!(order[0], ImageFormat::Ydg);
        assert_eq!(order[1], ImageFormat::Bmp);
        assert_eq!(order[2], ImageFormat::Png);
        assert_eq!(order[3], ImageFormat::Webp);
        assert_eq!(order[7], ImageFormat::Jpg);
        let legacy = probe_order_from_codes(&[1, 2, 5, 0, 0, 0, 0, 0]);
        assert_eq!(
            legacy,
            vec![ImageFormat::Png, ImageFormat::Bmp, ImageFormat::Psb]
        );
    }

    #[test]
    fn output_comparison_ignores_only_the_frame_number() {
        let first = CompositorFrame::new(1, Viewport::new(1024, 768));
        let mut next = first.clone();
        next.frame = 2;
        assert!(first.same_output(&next));
        next.dx_mode = 1;
        assert!(!first.same_output(&next));
    }

    #[test]
    fn image_format_tables_match_shared_extension_table() {
        for code in 1..=9u8 {
            assert_eq!(
                ImageFormat::from_code_v500(code).extension(),
                yu_format::image_ext::extension(code, true),
                "v500 code {code}"
            );
        }
        for code in 1..=5u8 {
            assert_eq!(
                ImageFormat::from_code(code).extension(),
                yu_format::image_ext::extension(code, false),
                "legacy code {code}"
            );
        }
    }
}
