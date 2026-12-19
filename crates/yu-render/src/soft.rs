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

#[allow(unused_imports)]
pub use imagefilters::apply_akarusa;
#[allow(unused_imports)]
pub use imagefilters::apply_bitwise;
#[allow(unused_imports)]
pub use imagefilters::apply_blur;
#[allow(unused_imports)]
pub use imagefilters::apply_diffusion;
#[allow(unused_imports)]
pub use imagefilters::apply_merge;
#[allow(unused_imports)]
pub use imagefilters::apply_mono;
#[allow(unused_imports)]
pub use imagefilters::apply_mosaic;
#[allow(unused_imports)]
pub use imagefilters::apply_raster;
#[allow(unused_imports)]
pub use imagefilters::apply_rotation;
#[allow(unused_imports)]
pub use imagefilters::apply_saido;
#[allow(unused_imports)]
pub use imagefilters::apply_sepia;
#[allow(unused_imports)]
pub use imagefilters::apply_whirlpool;
pub use imageop::apply_horizontal;
pub use imageop::apply_meido;
pub use imageop::apply_rect_paint;
pub use imageop::apply_resize;
pub use imageop::apply_reverse;
pub use imageop::apply_trim;
pub use imageop::apply_vertical;
pub use imageop::blend_transition;
pub use render::RenderOutput;
pub use render::SoftRenderer;
pub use render::frame_has_drawable_output;
pub use text::ComposedLayer;
pub use text::TextComposer;
pub use text::TextPaintStats;
pub use text::content_hash_rgba;
pub use text::text_base_key;
pub use text::texture_content_hash;
pub use texture::AssetIssue;
pub use texture::Texture;
pub use texture::TextureStore;

pub use crate::core::ImageCacheKey;
pub use crate::core::ImageOpSig;
pub use crate::core::ImageSource;
pub use crate::core::RenderReport;
pub use crate::core::SizeKey;
pub use crate::core::SizeSource;
pub use crate::core::SkippedOp;
pub use crate::core::Surface;
pub use crate::core::blit;
pub use crate::core::scale_region;
pub use crate::core::scale_region_display;
