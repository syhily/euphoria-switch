use yu_diag::Diag;
use yu_gfx::CompositorFrame;

use crate::core::TextureStore;
use crate::core::report::IntoSkip;

#[derive(Debug)]
pub struct SkipParts {
    pub code: String,
    pub detail: String,
    pub diag: Option<Diag>,
}

pub trait SkipInput {
    fn into_skip_parts(self) -> SkipParts;
}

impl SkipInput for Diag {
    fn into_skip_parts(self) -> SkipParts {
        let parts = IntoSkip::into_skip(self);
        SkipParts {
            code: parts.code,
            detail: parts.detail,
            diag: parts.diag,
        }
    }
}

impl SkipInput for &Diag {
    fn into_skip_parts(self) -> SkipParts {
        let parts = IntoSkip::into_skip(self);
        SkipParts {
            code: parts.code,
            detail: parts.detail,
            diag: parts.diag,
        }
    }
}

impl SkipInput for &str {
    fn into_skip_parts(self) -> SkipParts {
        let parts = IntoSkip::into_skip(self);
        SkipParts {
            code: parts.code,
            detail: parts.detail,
            diag: parts.diag,
        }
    }
}

impl SkipInput for String {
    fn into_skip_parts(self) -> SkipParts {
        let parts = IntoSkip::into_skip(self);
        SkipParts {
            code: parts.code,
            detail: parts.detail,
            diag: parts.diag,
        }
    }
}

pub fn op_kind(op: &yu_gfx::Op) -> &'static str {
    crate::core::report::op_kind(op)
}

pub fn op_target(op: &yu_gfx::Op) -> String {
    crate::core::report::op_target(op)
}

pub fn status_reason(op: &yu_gfx::Op) -> Option<&'static str> {
    crate::core::report::status_reason(op)
}

pub fn begin_frame_for(textures: &mut TextureStore, frame: &CompositorFrame) {
    textures.begin_frame_for(frame);
}

pub fn resolved_alpha_channel(textures: &mut TextureStore, key: &[u8]) -> bool {
    textures.resolved_alpha_channel(key)
}
