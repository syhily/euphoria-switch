#![forbid(unsafe_code)]
#![allow(clippy::result_large_err)]

pub mod imagefilters;
pub mod imageop;
pub mod render;
pub mod text;

pub mod png {
    pub use crate::core::png::*;
}
pub mod texture {
    pub use crate::core::texture::*;
}

pub use imageop::{
    apply_horizontal, apply_meido, apply_rect_paint, apply_resize, apply_reverse, apply_trim,
    apply_vertical, blend_transition,
};
#[allow(unused_imports)]
pub use imagefilters::{
    apply_akarusa, apply_bitwise, apply_blur, apply_diffusion, apply_merge, apply_mono,
    apply_mosaic, apply_raster, apply_rotation, apply_saido, apply_sepia, apply_whirlpool,
};
pub use render::{frame_has_drawable_output, RenderOutput, SoftRenderer};
pub use crate::core::{
    blit, scale_region, ImageCacheKey, ImageOpSig, ImageSource, RenderReport, SizeKey, SizeSource,
    SkippedOp, Surface,
};
pub use text::{
    content_hash_rgba, layer_base, layer_base_dims, text_base_key, texture_content_hash,
    ComposedLayer, TextComposer, TextPaintStats,
};
pub use texture::{AssetIssue, Texture, TextureStore};
