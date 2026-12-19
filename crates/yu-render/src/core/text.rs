mod face;
mod hash;
mod text_composer;

use std::collections::BTreeMap;
use std::hash::Hash;
use std::hash::Hasher;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

pub use face::FaceFallback;
pub use face::FaceKey;
use face::font_source_summary;
pub use hash::content_hash_rgba;
use hash::decode_fingerprint;
use hash::layout_header;
use hash::layout_prefix;
pub use hash::text_base_key;
pub use hash::texture_content_hash;
use rustc_hash::FxHashMap;
pub use text_composer::TextComposer;
use yu_font::AaMode;
use yu_font::DrawMode;
use yu_font::ENGINE_DEFAULT_FAMILIES;
use yu_font::FontRenderer;
use yu_font::FontSource;
use yu_font::Gradation;
use yu_font::Rgb;
use yu_font::Rotation;
use yu_font::StylePolicy;
use yu_font::TextStyle as FontStyle;
use yu_font::cache::CacheLimits;
use yu_font::cp932;
use yu_format::Codec;
use yu_format::text::TextCodec;
use yu_format::text::TextTransform;
use yu_format::text::TunnelTable;
use yu_gfx::LayerId;
use yu_gfx::TextDraw;
use yu_gfx::TextDrawKey;
use yu_gfx::TextLayoutFrame;
use yu_gfx::TextureRef;

use crate::core::texture::Texture;
use crate::core::tuning::RenderTuning;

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

fn incremental_identity(prev: u64, revision: u64, visible: u64, base_key: u64) -> u64 {
    let mut h = prev ^ 0x9e37_79b9_7f4a_7c15;
    h = (h ^ revision).wrapping_mul(0x100_0000_01b3);
    h = (h ^ visible).wrapping_mul(0x100_0000_01b3);
    (h ^ base_key).wrapping_mul(0x100_0000_01b3)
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

struct BaseCacheEntry {
    texture: Rc<Texture>,
    last_use: u64,
    bytes: u64,
}

const BASE_CACHE_BUDGET_BYTES: u64 = 64 * 1024 * 1024;
const BASE_CACHE_MAX_ENTRIES: usize = 32;

#[derive(Clone, Copy, Debug, Default)]
pub struct ComposeFrameStats {
    pub hits: u32,
    pub incremental: u32,
    pub full_bakes: u32,
    pub bake_ms: f64,
    pub hash_ms: f64,
    pub paint_ms: f64,
    pub base_ms: f64,

    pub max_dims: (u32, u32),

    pub base_cache_hits: u32,

    pub base_cache_stores: u32,
}

pub struct ComposeCacheEntry {
    revision: u64,
    base_key: u64,
    texture: Rc<Texture>,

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

#[derive(Clone, Default)]
struct LayoutStats {
    glyphs: usize,
    missing: usize,
    diags: Vec<String>,
}

impl LayoutStats {
    fn of(stats: &TextPaintStats) -> Self {
        Self {
            glyphs: stats.glyphs,
            missing: stats.missing,
            diags: stats
                .diags
                .iter()
                .filter(|d| !d.starts_with("text.font_init: "))
                .cloned()
                .collect(),
        }
    }

    fn paint_stats(&self, chars: usize) -> TextPaintStats {
        TextPaintStats {
            draws: chars,
            glyphs: self.glyphs,
            missing: self.missing,
            diags: self.diags.clone(),
            dirty: None,
        }
    }
}

const COMPOSE_CACHE_BUDGET_BYTES: u64 = 256 * 1024 * 1024;

const COMPOSE_CACHE_MAX_ENTRIES: usize = 8192;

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
}

#[derive(Clone)]
pub struct ComposedLayer {
    pub texture: Rc<Texture>,

    pub hash: u64,

    pub dirty: Option<TextRect>,

    pub prev_hash: Option<u64>,
}
