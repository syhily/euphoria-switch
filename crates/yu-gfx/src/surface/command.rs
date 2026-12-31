use smallvec::SmallVec;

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

    Blank,

    CatchUp,
}

impl SurfaceCommandKind {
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
            Self::Blank => "blank",
            Self::CatchUp => "catch_up",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SurfaceCommand {
    pub seq: u64,

    pub target: SurfaceKey,

    pub kind: SurfaceCommandKind,

    pub sources: SmallVec<[SurfaceSource; 2]>,

    pub result: SurfaceVersionId,
}
