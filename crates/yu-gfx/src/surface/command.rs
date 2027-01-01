use smallvec::SmallVec;

use crate::layer::SizeU32;
use crate::op::CopyRegion;
use crate::surface::Paint;
use crate::surface::PixelTransform;
use crate::surface::cgact_filter::CgactFilterOp;
use crate::surface::merge::Blend;
use crate::surface::version::SurfaceKey;
use crate::surface::version::SurfaceSource;
use crate::surface::version::SurfaceVersionId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceCommandKind {
    Paint,

    Merge,

    Scale,

    Resize,

    Filter,

    Mask,

    Transform,

    Rotation,

    Copy,

    Transition,

    Blank,

    Load,

    CatchUp,
}

impl SurfaceCommandKind {
    pub const ALL: [Self; 13] = [
        Self::Paint,
        Self::Merge,
        Self::Scale,
        Self::Resize,
        Self::Filter,
        Self::Mask,
        Self::Transform,
        Self::Rotation,
        Self::Copy,
        Self::Transition,
        Self::Blank,
        Self::Load,
        Self::CatchUp,
    ];

    pub const COUNT: usize = Self::ALL.len();

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Paint => "paint",
            Self::Merge => "merge",
            Self::Scale => "scale",
            Self::Resize => "resize",
            Self::Filter => "filter",
            Self::Mask => "mask",
            Self::Transform => "transform",
            Self::Rotation => "rotation",
            Self::Copy => "copy",
            Self::Transition => "transition",
            Self::Blank => "blank",
            Self::Load => "load",
            Self::CatchUp => "catch_up",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum SurfaceOpClass {
    PageClear,

    Load,

    Meido,

    Text,

    Glyph,

    Mask,

    Merge,

    Scale,

    ScaleHundredths,

    Size4,

    Rotation,

    Resize,

    Transform,

    Filter,

    Repaint,

    Copy,

    Transition,

    CatchUp,
}

impl SurfaceOpClass {
    pub const ALL: [Self; 18] = [
        Self::PageClear,
        Self::Load,
        Self::Meido,
        Self::Text,
        Self::Glyph,
        Self::Mask,
        Self::Merge,
        Self::Scale,
        Self::ScaleHundredths,
        Self::Size4,
        Self::Rotation,
        Self::Resize,
        Self::Transform,
        Self::Filter,
        Self::Repaint,
        Self::Copy,
        Self::Transition,
        Self::CatchUp,
    ];

    pub const COUNT: usize = Self::ALL.len();

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::PageClear => "page_clear",
            Self::Load => "load",
            Self::Meido => "meido",
            Self::Text => "text",
            Self::Glyph => "glyph",
            Self::Mask => "mask",
            Self::Merge => "merge",
            Self::Scale => "scale",
            Self::ScaleHundredths => "scale_hundredths",
            Self::Size4 => "size4",
            Self::Rotation => "rotation",
            Self::Resize => "resize",
            Self::Transform => "transform",
            Self::Filter => "filter",
            Self::Repaint => "repaint",
            Self::Copy => "copy",
            Self::Transition => "transition",
            Self::CatchUp => "catch_up",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SurfaceOp {
    PageClear,

    Load,

    Meido(i64),

    Text(crate::text::TextDraw),

    Glyph,

    Mask,

    Merge(Blend),

    Scale {
        size: SizeU32,

        linear: bool,

        region: Option<[i32; 4]>,
    },

    ScaleHundredths {
        size: SizeU32,

        region: [i64; 4],
    },

    Size4 {
        size: SizeU32,

        region: Option<[i32; 4]>,

        supersample: bool,
    },

    Rotation {
        degrees: i64,

        reuse: bool,
    },

    Resize {
        x: i64,

        y: i64,

        x2: i64,

        y2: i64,
    },

    Transform(PixelTransform),

    Filter {
        region: Option<(i64, i64, i64, i64)>,

        op: CgactFilterOp,
    },

    Repaint {
        paint: Paint,

        region: Option<(i64, i64, i64, i64)>,
    },

    Copy {
        region: CopyRegion,

        display: SizeU32,
    },

    Transition {
        masked: bool,

        dx: i64,

        dy: i64,

        blend: i64,

        blend2: Option<i64>,
    },

    CatchUp,
}

impl SurfaceOp {
    pub const fn probe_class(&self) -> SurfaceOpClass {
        match self {
            Self::PageClear => SurfaceOpClass::PageClear,
            Self::Load => SurfaceOpClass::Load,
            Self::Meido(_) => SurfaceOpClass::Meido,
            Self::Text(_) => SurfaceOpClass::Text,
            Self::Glyph => SurfaceOpClass::Glyph,
            Self::Mask => SurfaceOpClass::Mask,
            Self::Merge(_) => SurfaceOpClass::Merge,
            Self::Scale { .. } => SurfaceOpClass::Scale,
            Self::ScaleHundredths { .. } => SurfaceOpClass::ScaleHundredths,
            Self::Size4 { .. } => SurfaceOpClass::Size4,
            Self::Rotation { .. } => SurfaceOpClass::Rotation,
            Self::Resize { .. } => SurfaceOpClass::Resize,
            Self::Transform(_) => SurfaceOpClass::Transform,
            Self::Filter { .. } => SurfaceOpClass::Filter,
            Self::Repaint { .. } => SurfaceOpClass::Repaint,
            Self::Copy { .. } => SurfaceOpClass::Copy,
            Self::Transition { .. } => SurfaceOpClass::Transition,
            Self::CatchUp => SurfaceOpClass::CatchUp,
        }
    }

    pub fn kind(&self) -> SurfaceCommandKind {
        match self {
            Self::PageClear => SurfaceCommandKind::Blank,
            Self::Load => SurfaceCommandKind::Load,
            Self::Text(_) | Self::Glyph | Self::Repaint { .. } => SurfaceCommandKind::Paint,
            Self::Meido(_) | Self::Filter { .. } => SurfaceCommandKind::Filter,
            Self::Mask => SurfaceCommandKind::Mask,
            Self::Merge(_) => SurfaceCommandKind::Merge,
            Self::Scale { .. } | Self::ScaleHundredths { .. } | Self::Size4 { .. } => SurfaceCommandKind::Scale,
            Self::Rotation { .. } => SurfaceCommandKind::Rotation,
            Self::Resize { .. } => SurfaceCommandKind::Resize,
            Self::Transform(_) => SurfaceCommandKind::Transform,
            Self::Copy { .. } => SurfaceCommandKind::Copy,
            Self::Transition { .. } => SurfaceCommandKind::Transition,
            Self::CatchUp => SurfaceCommandKind::CatchUp,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SurfaceCommand {
    pub seq: u64,

    pub target: SurfaceKey,

    pub op: SurfaceOp,

    pub sources: SmallVec<[SurfaceSource; 2]>,

    pub result: SurfaceVersionId,
}
