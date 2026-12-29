use std::collections::BTreeMap;
use std::rc::Rc;

use yu_diag::Diag;
use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::TextureRef;

use crate::core::Texture;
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

pub fn texture_target_bytes(op: &yu_gfx::Op) -> Option<&[u8]> {
    crate::core::report::texture_target_bytes(op)
}

pub type BaseTextureParts<'a> = (&'a TextureRef, Option<[u8; 4]>, Option<(u32, u32)>);

pub fn select_base_texture<'a>(
    layer: Option<&'a Layer>,
    fallback: Option<&'a TextureRef>,
    recorded: Option<&'a yu_gfx::ImageTargetBase>,
    solid_size: Option<(u32, u32)>,
) -> Result<BaseTextureParts<'a>, Diag> {
    crate::core::texture::select_base_texture(layer, fallback, recorded, solid_size)
}

pub fn text_images_for_draws(
    textures: &mut TextureStore,
    draws: &[&yu_gfx::TextDraw],
) -> BTreeMap<Vec<u8>, Rc<Texture>> {
    crate::core::text::text_images_for_draws(textures, draws)
}

pub fn begin_frame_for(textures: &mut TextureStore, frame: &CompositorFrame) {
    textures.begin_frame_for(frame);
}

pub fn resolved_alpha_channel(textures: &mut TextureStore, key: &[u8]) -> bool {
    textures.resolved_alpha_channel(key)
}
