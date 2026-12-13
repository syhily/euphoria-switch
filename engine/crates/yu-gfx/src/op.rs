use std::sync::Arc;

use crate::group::GroupDraw;
use crate::layer::{CopyId, EngineValue, Layer, LayerId, SizeU32, TextureRef};
use crate::text::TextDraw;
use crate::transition::TransitionDraw;

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Layer(Arc<Layer>),

    Group(GroupDraw),

    Transition(TransitionDraw),

    Mask(MaskDraw),

    Copy(CopyOp),

    Image(ImageOp),
}

impl Op {
    pub fn status(&self) -> OpStatus {
        match self {
            Self::Layer(l) => map_layer_status(l.status),
            Self::Group(g) => map_layer_status(g.layer.status),
            Self::Transition(t) => map_layer_status(t.layer.status),
            Self::Mask(m) => map_layer_status(m.layer.status),
            Self::Copy(c) => c.status,
            Self::Image(i) => i.status,
        }
    }
}

fn map_layer_status(s: crate::layer::LayerStatus) -> OpStatus {
    match s {
        crate::layer::LayerStatus::Executable => OpStatus::Executable,
        crate::layer::LayerStatus::Unimplemented(why) => OpStatus::Unimplemented(why),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpStatus {
    Executable,

    Unimplemented(&'static str),
}

#[derive(Clone, Debug, PartialEq)]
pub struct MaskDraw {
    pub layer: Arc<Layer>,

    pub mask: LayerId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyKind {
    Copy,

    Copy2,

    TexCopy,

    TexSsCopy,
}

impl CopyKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::Copy2 => "copy2",
            Self::TexCopy => "texcopy",
            Self::TexSsCopy => "texsscopy",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CopySource {
    Layer(LayerId),

    Group(LayerId),

    Screen(LayerId),
}

impl CopySource {
    pub const fn is_screen(&self) -> bool {
        matches!(self, Self::Screen(_))
    }

    pub fn layer(&self) -> Option<&LayerId> {
        match self {
            Self::Layer(id) | Self::Group(id) | Self::Screen(id) => Some(id),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyRegion {
    Full,

    Partial {
        x: Option<i64>,
        y: Option<i64>,
        x2: Option<i64>,
        y2: Option<i64>,
    },
}

impl CopyRegion {
    pub(crate) fn is_glyph_cell(self) -> bool {
        matches!(self, Self::Partial {x: Some(x), y: Some(y), x2: Some(x2), y2: Some(y2)}
            if x >= 0 && y >= 0 && (x..=x.saturating_add(511)).contains(&x2) && (y..=y.saturating_add(511)).contains(&y2))
    }

    pub fn resolve(&self, width: u32, height: u32) -> (i64, i64, i64, i64) {
        match *self {
            CopyRegion::Full => (
                0,
                0,
                i64::from(width).saturating_sub(1),
                i64::from(height).saturating_sub(1),
            ),
            CopyRegion::Partial { x, y, x2, y2 } => (
                x.unwrap_or(0),
                y.unwrap_or(0),
                x2.unwrap_or_else(|| i64::from(width).saturating_sub(1)),
                y2.unwrap_or_else(|| i64::from(height).saturating_sub(1)),
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyTiming {
    CommandCurrent,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CopyOp {
    pub seq: u64,

    pub id: CopyId,
    pub kind: CopyKind,
    pub source: CopySource,

    pub source_texture: Option<TextureRef>,

    pub dest_texture_before: Option<TextureRef>,

    pub blank_if_source_missing: bool,

    pub texts: Vec<TextDraw>,

    pub dest: LayerId,
    pub region: CopyRegion,
    pub timing: CopyTiming,
    pub status: OpStatus,
}

impl CopyOp {
    /// Layer copies retain the source canvas. Screen and group copies use the requested extent.
    pub fn output_size(&self, width: u32, height: u32) -> Option<(u32, u32)> {
        if matches!(self.source, CopySource::Layer(_)) {
            return Some((width, height));
        }
        let (x0, y0, x1, y1) = self.region.resolve(width, height);
        if x1 < x0 || y1 < y0 {
            return Some((width, height));
        }
        let extent = |a: i64, b: i64| u32::try_from(b.checked_sub(a)?.checked_add(1)?).ok();
        let size = (extent(x0, x1)?, extent(y0, y1)?);
        const MAX_COPY_PIXELS: u64 = 128 * 1024 * 1024 / 4;
        (u64::from(size.0) * u64::from(size.1) <= MAX_COPY_PIXELS).then_some(size)
    }

    #[must_use]
    pub fn has_frozen_empty_source(&self) -> bool {
        self.blank_if_source_missing && self.source_texture == Some(TextureRef::None)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageAction {
    RectPaint,
    RectPaint2,
    RectPaint3,
    Text,
    SizeNearest,
    SizeBilinear,
    Rotation,
    Resize,
    Trim,
    Merge,
    Merge2,

    Reverse,

    Horizontal,

    Vertical,
    Other(&'static str),
}

impl ImageAction {
    pub fn name(&self) -> &str {
        match self {
            Self::RectPaint => "rectpaint",
            Self::RectPaint2 => "rectpaint2",
            Self::RectPaint3 => "rectpaint3",
            Self::Text => "text",
            Self::SizeNearest => "size",
            Self::SizeBilinear => "size2",
            Self::Rotation => "rotation",
            Self::Resize => "resize",
            Self::Trim => "trim",
            Self::Merge => "merge",
            Self::Merge2 => "merge2",
            Self::Reverse => "reverse",
            Self::Horizontal => "horizontal",
            Self::Vertical => "vertical",
            Self::Other(s) => s,
        }
    }

    pub fn is_scale(&self) -> bool {
        matches!(
            self,
            Self::SizeNearest | Self::SizeBilinear | Self::Other("size3" | "size4" | "size5")
        )
    }

    pub fn is_resize(&self) -> bool {
        matches!(self, Self::Resize)
    }

    pub fn is_trim(&self) -> bool {
        matches!(self, Self::Trim)
    }

    pub fn is_meido(&self) -> bool {
        matches!(self, Self::Other("meido"))
    }

    #[must_use]
    pub fn is_color_filter(&self) -> bool {
        matches!(
            self,
            Self::Other("meido" | "saido" | "akarusa" | "mono" | "sepia")
        )
    }

    pub fn is_in_place_filter(&self) -> bool {
        if matches!(self, Self::Rotation | Self::Resize | Self::Trim) {
            return true;
        }
        matches!(
            self,
            Self::Other(
                "meido"
                    | "saido"
                    | "akarusa"
                    | "mono"
                    | "sepia"
                    | "mosaic"
                    | "blur"
                    | "blur2"
                    | "blur3"
                    | "blur4"
                    | "blur5"
                    | "blur6"
                    | "diffusion"
                    | "whirlpool"
                    | "raster"
                    | "raster1"
                    | "raster2"
                    | "raster3"
                    | "rotation2"
            )
        )
    }

    pub fn is_layer_composite(&self) -> bool {
        matches!(
            self,
            Self::Merge | Self::Merge2 | Self::Other("xor" | "and" | "mask_alpha")
        )
    }

    pub fn changes_extent(&self) -> bool {
        self.is_resize() || self.is_trim()
    }

    #[must_use]
    pub fn reads_source_pixels(&self) -> bool {
        !matches!(self, Self::RectPaint | Self::RectPaint2 | Self::RectPaint3)
    }

    pub fn is_bilinear_scale(&self) -> bool {
        matches!(
            self,
            Self::SizeBilinear | Self::Other("size3" | "size4" | "size5")
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImageTargetBase {
    pub texture: TextureRef,

    pub fill: Option<[u8; 4]>,

    pub size: Option<SizeU32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImageOp {
    pub seq: u64,

    pub source: LayerId,

    pub source2: Option<LayerId>,

    pub source3: Option<LayerId>,

    pub target: Option<LayerId>,

    pub source_texture: Option<TextureRef>,

    pub target_base: Option<ImageTargetBase>,
    pub texts: Vec<TextDraw>,
    pub texts_signature: u64,

    pub action: ImageAction,

    pub set: Option<EngineValue>,

    pub set2: Option<EngineValue>,

    pub set_str: Option<Vec<u8>>,

    pub sx: Option<f64>,

    pub sy: Option<f64>,

    pub x: Option<f64>,
    pub y: Option<f64>,
    pub x2: Option<f64>,
    pub y2: Option<f64>,

    pub region_from_fixed: bool,

    pub alpha_aware: bool,

    pub source_alpha: i16,

    pub target_alpha: i16,

    pub resize_base: Option<(u32, u32)>,
    pub status: OpStatus,
}
