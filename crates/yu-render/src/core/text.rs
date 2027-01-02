mod base_cache;
mod catalog;
mod compose_cache;
mod composer;
mod config;
mod decode;
mod face;
mod font_resolve;
mod glyph_paint;
mod hash;
mod layout_cache;
mod layout_paint;
mod prefetch;

use std::rc::Rc;

pub use compose_cache::LayerComposeInput;
pub use composer::TextComposer;
pub use face::FaceFallback;
pub use face::FaceKey;
pub use hash::content_hash_rgba;
pub use hash::text_base_key;
pub use hash::texture_content_hash;
use layout_cache::LayoutStats;
use yu_gfx::HoldKind;
use yu_gfx::Pixels;
use yu_gfx::TextDrawKey;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextRect {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}

impl TextRect {
    fn union(self, other: TextRect) -> TextRect {
        TextRect {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }
}

fn touch_rect(dirty: &mut Option<TextRect>, x: i32, y: i32, w: i32, h: i32, sw: u32, sh: u32) {
    if w <= 0 || h <= 0 || sw == 0 || sh == 0 {
        return;
    }
    let x0 = x.max(0).min(sw as i32);
    let y0 = y.max(0).min(sh as i32);
    let x1 = x.saturating_add(w).max(0).min(sw as i32);
    let y1 = y.saturating_add(h).max(0).min(sh as i32);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let r = TextRect {
        x0: x0 as u32,
        y0: y0 as u32,
        x1: x1 as u32,
        y1: y1 as u32,
    };
    *dirty = Some(match *dirty {
        None => r,
        Some(d) => d.union(r),
    });
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextPaintStats {
    pub draws: usize,
    pub glyphs: usize,
    pub missing: usize,
    pub diags: Vec<String>,
    pub dirty: Option<TextRect>,
}

impl TextPaintStats {
    fn note(&mut self, what: &str) {
        if !self.diags.iter().any(|d| d == what) {
            self.diags.push(what.to_string());
            self.diags.sort();
        }
    }

    fn merge(&mut self, other: TextPaintStats) {
        self.draws += other.draws;
        self.glyphs += other.glyphs;
        self.missing += other.missing;
        for d in other.diags {
            self.note(&d);
        }
    }
}

pub struct ComposeCacheEntry {
    revision: u64,
    base_key: u64,
    texture: Pixels,
    kind: CachedKind,
    hash: u64,
    last_use: u64,
    bytes: u64,
}

enum CachedKind {
    Draws {
        baked: Vec<TextDrawKey>,
    },

    Layout {
        header: u64,
        prefix: u64,
        visible: usize,
        stats: LayoutStats,
    },
}

#[cfg(target_os = "horizon")]
const COMPOSE_CACHE_BUDGET_BYTES: u64 = 48 * 1024 * 1024;
#[cfg(not(target_os = "horizon"))]
const COMPOSE_CACHE_BUDGET_BYTES: u64 = 256 * 1024 * 1024;
#[cfg(target_os = "horizon")]
const COMPOSE_CACHE_MAX_ENTRIES: usize = 1024;
#[cfg(not(target_os = "horizon"))]
const COMPOSE_CACHE_MAX_ENTRIES: usize = 8192;
#[cfg(target_os = "horizon")]
const DECODE_CACHE_MAX_ENTRIES: usize = 1024;
#[cfg(not(target_os = "horizon"))]
const DECODE_CACHE_MAX_ENTRIES: usize = 4096;

pub(crate) struct DecodedDisplay {
    source: Vec<u8>,
    chars: Vec<char>,
    invalid: usize,
}

pub struct GlyphPlacement {
    pub x: i32,
    pub y: i32,
    pub image: std::sync::Arc<yu_font::GlyphImage>,
    pub blend: bool,
    pub mask: Option<GlyphMask>,
}

#[derive(Clone)]
pub struct GlyphMask {
    pub coverage: std::sync::Arc<yu_font::GlyphBitmap>,
    pub tint: yu_font::Rgb,
}

pub struct ComposedLayer {
    pub texture: Pixels,
    pub hash: u64,
    pub dirty: Option<TextRect>,
    pub prev_hash: Option<u64>,
}

impl Clone for ComposedLayer {
    #[track_caller]
    fn clone(&self) -> Self {
        Self {
            texture: self.texture.share_as(HoldKind::Cache),
            hash: self.hash,
            dirty: self.dirty,
            prev_hash: self.prev_hash,
        }
    }
}

#[cfg(feature = "backend-wgpu")]
pub fn text_images_for_draws(
    textures: &mut crate::core::TextureStore,
    draws: &[&yu_gfx::TextDraw],
) -> std::collections::BTreeMap<Vec<u8>, Pixels> {
    let mut images = std::collections::BTreeMap::new();
    for draw in draws {
        let Some(image) = &draw.image else {
            continue;
        };
        if images.contains_key(&image.asset) {
            continue;
        }
        if let Ok(texture) = textures.resolve_shared(&image.asset, HoldKind::Cache) {
            images.insert(image.asset.clone(), texture);
        }
    }
    images
}
