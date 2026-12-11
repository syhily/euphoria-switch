#![allow(clippy::result_large_err)]

pub mod cache;
pub mod code;
pub mod color;
pub mod config;
pub mod cp932;
pub mod image;
pub mod layout;
pub mod raster;
pub mod render;
pub mod source;
pub mod style;

pub use cache::{CacheLimits, CacheStats, GlyphCache, GlyphKey};
pub use color::{Rgb, Rgba};
pub use config::{FontCommand, FontSlot};
pub use image::{GlyphBitmap, GlyphImage, GlyphRun};
pub use layout::{HorizontalLayout, PlacedGlyph, TextLayout};
pub use raster::{RasterParams, Rasterizer};
pub use render::{compose_glyph, render_glyph_once, FontRenderer};
pub use source::{
    families_from_bytes, FaceId, FaceInfo, FaceOrigin, FaceStyle, FamilyEntry, FontSource, ResolvedFace,
    ENGINE_DEFAULT_FAMILIES,
};
pub use style::{
    AaMode, Capability, DrawMode, Gradation, GradationScope, Italic, Kerning, Outline, OutlineJoin, Rotation, Shadow,
    StylePolicy, Support, TextStyle, CAPABILITIES,
};
