use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::color::Rgb;
use crate::face::FaceId;
use crate::style::AaMode;
use crate::style::DrawMode;
use crate::style::Gradation;
use crate::style::GradationScope;
use crate::style::Italic;
use crate::style::Kerning;
use crate::style::Outline;
use crate::style::OutlineJoin;
use crate::style::Rotation;
use crate::style::Shadow;
use crate::style::StylePolicy;
use crate::style::unverified;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub face: FaceId,

    pub sx: u16,

    pub sy: u16,
    pub bold: bool,
    pub italic: Italic,
    pub aa: AaMode,
    pub color: Rgb,
    pub color2: Rgb,
    pub gradation: Gradation,
    pub gradation_scope: GradationScope,
    pub draw_mode: DrawMode,
    pub rotation: Rotation,
    pub outline: Option<Outline>,
    pub shadow: Option<Shadow>,
    pub kerning: Kerning,
}

impl TextStyle {
    #[must_use]
    pub const fn engine_default(face: FaceId) -> Self {
        Self {
            face,
            sx: 20,
            sy: 20,
            bold: false,
            italic: Italic::None,
            aa: AaMode::Grayscale,
            color: Rgb::WHITE,
            color2: Rgb::WHITE,
            gradation: Gradation::Direction { octant: 1 },
            gradation_scope: GradationScope::PerGlyph,
            draw_mode: DrawMode::Replace,
            rotation: Rotation::None,
            outline: None,
            shadow: None,
            kerning: Kerning::None,
        }
    }

    pub fn validate(&self, policy: StylePolicy) -> Result<(), Diag> {
        self.validate_all(policy).into_iter().next().map_or(Ok(()), Err)
    }

    #[must_use]
    pub fn validate_all(&self, policy: StylePolicy) -> Vec<Diag> {
        let mut out = Vec::new();
        if self.sx > 0x100 || self.sy > 0x100 {
            out.push(
                Diag::fatal(code::font::STYLE_RANGE, Boundary::Domain).with_detail(format!(
                    "SX/SY must be 0..=256 (engine clamps); got {}x{}",
                    self.sx, self.sy
                )),
            );
        }
        if self.aa == AaMode::ClearType {
            out.push(
                Diag::unimplemented(code::font::UNIMPLEMENTED, Boundary::Domain)
                    .with_detail("ClearType: 0.495 imports no ClearType quality/API; no evidence"),
            );
        }
        if let Some(o) = self.outline {
            if o.join == OutlineJoin::Miter {
                out.push(
                    Diag::unimplemented(code::font::UNIMPLEMENTED, Boundary::Domain)
                        .with_detail("miter outline join is not implemented; use Round"),
                );
            }
            if !(1..=16).contains(&o.width) {
                out.push(
                    Diag::fatal(code::font::STYLE_RANGE, Boundary::Domain)
                        .with_detail(format!("outline width must be 1..=16; got {}", o.width)),
                );
            }
        }
        if let Some(s) = self.shadow {
            if s.blur != 0 {
                out.push(
                    Diag::unimplemented(code::font::UNIMPLEMENTED, Boundary::Domain)
                        .with_detail("shadow blur has no engine evidence; only blur=0 is implemented"),
                );
            }
        }
        if policy == StylePolicy::Reference {
            return out;
        }

        if self.italic != Italic::None {
            out.push(unverified("italic", "FONT has no italic parameter in 0.495"));
        }
        if self.outline.is_some() {
            out.push(unverified("outline", "FONT has no outline parameter in 0.495"));
        }
        if self.shadow.is_some() {
            out.push(unverified("shadow", "FONT has no shadow parameter in 0.495"));
        }
        if self.rotation != Rotation::None {
            out.push(unverified(
                "ROTATION",
                "parameter exists but no 0.495 text rendering use was observed",
            ));
        }
        let visible_gradient = self.gradation != Gradation::None && self.color != self.color2;
        if visible_gradient {
            out.push(unverified(
                "GRADATION/COLOR2",
                "gradient direction is not documented; only equal COLOR/COLOR2 is safe in strict mode",
            ));
        }
        if self.kerning != Kerning::None {
            out.push(unverified(
                "kerning",
                "engine draws per character with TextOutA; font kerning changes parity",
            ));
        }
        out
    }

    #[must_use]
    pub fn with_face(mut self, face: FaceId) -> Self {
        self.face = face;
        self
    }
}
