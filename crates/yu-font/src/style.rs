mod text_style;
pub use text_style::TextStyle;

use yu_diag::{Boundary, Diag};

use crate::code;
use crate::color::Rgb;
use crate::source::FaceId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Support {
    Confirmed,

    Likely,

    Unverified,

    Unimplemented,
}

#[derive(Clone, Copy, Debug)]
pub struct Capability {
    pub name: &'static str,
    pub support: Support,
    pub note: &'static str,
}

pub const CAPABILITIES: &[Capability] = &[
    Capability {
        name: "SX/SY",
        support: Support::Confirmed,
        note: "engine stores 0..=0x100 px per axis; default 20; ERIS uses 12",
    },
    Capability {
        name: "BOLD",
        support: Support::Confirmed,
        note: "lfWeight 400/700 in LOGFONTA; bold face first, GDI-style synthetic bold otherwise",
    },
    Capability {
        name: "ANTIALIASING",
        support: Support::Confirmed,
        note: "boolean selects AA/non-AA compositor; default 1; ERIS dialogue sets 0",
    },
    Capability {
        name: "COLOR",
        support: Support::Confirmed,
        note: "0xRRGGBB, default 0xffffff",
    },
    Capability {
        name: "COLOR2",
        support: Support::Confirmed,
        note: "second stop of the documented gradient; default 0xffffff",
    },
    Capability {
        name: "GRADATION",
        support: Support::Likely,
        note: "engine stores 0..=8 (default 1); direction mapping is inferred, not documented",
    },
    Capability {
        name: "DRAWMODE",
        support: Support::Confirmed,
        note: "0=replace incl. transparent, 1=alpha blend (manual)",
    },
    Capability {
        name: "ROTATION",
        support: Support::Unverified,
        note: "engine stores 0..=8 (default 0) but 0.495 rendering use is not observed",
    },
    Capability {
        name: "italic",
        support: Support::Unverified,
        note: "no FONT parameter in 0.495; API extension, italic face preferred, then fixed shear",
    },
    Capability {
        name: "outline",
        support: Support::Unverified,
        note: "no FONT parameter in 0.495; coverage dilation, round join, fixed AA",
    },
    Capability {
        name: "shadow",
        support: Support::Unverified,
        note: "no FONT parameter in 0.495; integer offset only, blur unimplemented",
    },
    Capability {
        name: "kerning",
        support: Support::Unverified,
        note: "engine draws one character per TextOutA; font kern is opt-in only",
    },
    Capability {
        name: "ClearType",
        support: Support::Unimplemented,
        note: "no ClearType import/quality in the 0.495 engine",
    },
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AaMode {
    #[default]
    Grayscale,

    None,

    ClearType,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DrawMode {
    #[default]
    Replace,

    Blend,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Rotation {
    #[default]
    None,

    Octant(u8),
}

impl Rotation {
    #[must_use]
    pub fn from_script(value: i64) -> Option<Self> {
        match value {
            0 => Some(Self::None),
            1..=8 => Some(Self::Octant(value as u8)),
            _ => None,
        }
    }

    #[must_use]
    pub fn degrees(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::Octant(n) => f32::from(n) * 45.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Gradation {
    None,

    Direction { octant: u8 },
}

impl Default for Gradation {
    fn default() -> Self {
        Self::Direction { octant: 1 }
    }
}

impl Gradation {
    #[must_use]
    pub fn from_script(value: i64) -> Option<Self> {
        match value {
            0 => Some(Self::None),
            1..=8 => Some(Self::Direction {
                octant: value as u8,
            }),
            _ => None,
        }
    }

    #[must_use]
    pub fn octant(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Direction { octant } => octant,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GradationScope {
    #[default]
    PerGlyph,

    WholeRun,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Italic {
    #[default]
    None,

    Face,

    Synthetic {
        degrees: f32,
    },
}

impl Italic {
    #[must_use]
    pub fn shear_tan(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::Face => 12.0_f32.to_radians().tan(),
            Self::Synthetic { degrees } => {
                let d = degrees.clamp(-45.0, 45.0);
                d.to_radians().tan()
            }
        }
    }

    #[must_use]
    pub fn quantized(self) -> i16 {
        match self {
            Self::None => 0,
            Self::Face => i16::MIN,
            Self::Synthetic { degrees } => (degrees.clamp(-45.0, 45.0) * 100.0).round() as i16,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OutlineJoin {
    #[default]
    Round,
    Miter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Outline {
    pub width: u8,
    pub color: Rgb,
    pub join: OutlineJoin,
}

impl Outline {
    #[must_use]
    pub const fn new(width: u8, color: Rgb) -> Self {
        Self {
            width,
            color,
            join: OutlineJoin::Round,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Shadow {
    pub dx: i16,

    pub dy: i16,
    pub color: Rgb,

    pub blur: u8,

    pub include_outline: bool,
}

impl Shadow {
    #[must_use]
    pub const fn new(dx: i16, dy: i16, color: Rgb) -> Self {
        Self {
            dx,
            dy,
            color,
            blur: 0,
            include_outline: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kerning {
    #[default]
    None,

    Font,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StylePolicy {
    #[default]
    Strict,

    Reference,
}

fn unverified(feature: &str, why: &str) -> Diag {
    Diag::unimplemented(code::font::UNVERIFIED, Boundary::Domain).with_detail(format!(
        "{feature}: {why}; use StylePolicy::Reference to render it"
    ))
}
