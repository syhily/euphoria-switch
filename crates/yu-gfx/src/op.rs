mod image_action;

use std::rc::Rc;

pub use image_action::ImageAction;

use crate::layer::CopyId;
use crate::layer::EngineValue;
use crate::layer::Layer;
use crate::layer::LayerId;
use crate::layer::SizeU32;
use crate::layer::TextureRef;
use crate::text::TextDraw;
use crate::transition::TransitionDraw;

#[derive(Clone, Debug, PartialEq)]
pub struct GroupDraw {
    pub layer: Rc<Layer>,
    pub offscreen: crate::layer::LayerId,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Layer(Rc<Layer>),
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
    pub layer: Rc<Layer>,
    pub mask: LayerId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyKind {
    Copy,
    Copy2,
    TexCopy,
}

impl CopyKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::Copy2 => "copy2",
            Self::TexCopy => "texcopy",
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

    pub(crate) fn layer_mut(&mut self) -> Option<&mut LayerId> {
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
    pub fn output_size(&self, width: u32, height: u32) -> Option<(u32, u32)> {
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

#[derive(Clone, Debug, PartialEq)]
pub struct ImageOpInput<'a> {
    pub name: &'a str,
    pub action: ImageAction,
    pub source: LayerId,
    pub target: Option<LayerId>,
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ImageOpLogMeta {
    pub explicit_target: bool,
    pub executable: bool,
    pub flag_effect: Option<bool>,
    pub scaled_size: Option<SizeU32>,
    pub scale_source_alpha: Option<bool>,
}
