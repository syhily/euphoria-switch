mod image_action;

use std::rc::Rc;

pub use image_action::ImageAction;

use crate::layer::EngineValue;
use crate::layer::Layer;
use crate::layer::LayerId;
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
}

impl Op {
    pub fn status(&self) -> OpStatus {
        match self {
            Self::Layer(l) => map_layer_status(l.status),
            Self::Group(g) => map_layer_status(g.layer.status),
            Self::Transition(t) => map_layer_status(t.layer.status),
            Self::Mask(m) => map_layer_status(m.layer.status),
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
