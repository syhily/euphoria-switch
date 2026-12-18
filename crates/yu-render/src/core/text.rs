mod text_composer;
pub use text_composer::TextComposer;

use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use rustc_hash::FxHashMap;

use yu_font::cache::CacheLimits;
use yu_font::{
    cp932, AaMode, DrawMode, FontRenderer, FontSource, Gradation, Rgb, Rotation, StylePolicy,
    TextStyle as FontStyle, ENGINE_DEFAULT_FAMILIES,
};
use yu_format::text::{TextCodec, TextTransform, TunnelTable};
use yu_format::Codec;
use yu_gfx::{LayerId, TextDraw, TextDrawKey, TextLayoutFrame, TextureRef};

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

fn decode_fingerprint(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

#[must_use]
pub fn content_hash_rgba(width: u32, height: u32, rgba: &[u8]) -> u64 {
    const PRIME: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut h = 0xcbf2_9ce4_8422_2325_u64 ^ (u64::from(width) << 32) ^ u64::from(height);
    let mut chunks = rgba.chunks_exact(8);
    for chunk in &mut chunks {
        let word = u64::from_le_bytes(chunk.try_into().expect("chunks_exact(8) yields length 8"));
        h = (h ^ word).wrapping_mul(PRIME);
        h ^= h >> 32;
    }
    let rest = chunks.remainder();
    if !rest.is_empty() {
        let mut tail = [0u8; 8];
        tail[..rest.len()].copy_from_slice(rest);
        h = (h ^ u64::from_le_bytes(tail)).wrapping_mul(PRIME);
        h ^= h >> 32;
    }

    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    h = h.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    h ^= h >> 33;
    h
}

pub fn texture_content_hash(texture: &Texture) -> u64 {
    content_hash_rgba(texture.width, texture.height, &texture.rgba)
}

pub fn text_base_key(texture: &TextureRef, override_hash: Option<u64>) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;

    let mut feed = |bytes: &[u8]| {
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x100_0000_01b3);
        }
    };
    match texture {
        TextureRef::Asset(key) => {
            feed(b"A");
            feed(key);
        }
        TextureRef::SolidBlack1x1 => feed(b"B"),
        TextureRef::Movie { asset, frame } => {
            feed(b"Y");
            feed(asset);
            feed(&frame.to_le_bytes());
        }
        TextureRef::Snapshot(id) => {
            feed(b"S");
            feed(&id.0.to_le_bytes());
        }
        TextureRef::Offscreen(id) => {
            feed(b"O");
            feed(id.as_bytes());
        }
        TextureRef::None => feed(b"E"),
    }
    if let Some(hash) = override_hash {
        feed(b"X");
        feed(&hash.to_le_bytes());
    }
    h
}

fn layout_header(layout: &TextLayoutFrame) -> u64 {
    let mut hasher = rustc_hash::FxHasher::default();
    layout.origin.hash(&mut hasher);
    layout.style.hash(&mut hasher);
    layout.line_height.hash(&mut hasher);
    hasher.finish()
}

fn layout_prefix(layout: &TextLayoutFrame, len: usize) -> u64 {
    let mut hasher = rustc_hash::FxHasher::default();
    len.hash(&mut hasher);
    for glyph in layout.glyphs.iter().take(len) {
        glyph.bytes.hash(&mut hasher);
        glyph.codec.hash(&mut hasher);
        glyph.x.hash(&mut hasher);
        glyph.y.hash(&mut hasher);
        glyph.width.hash(&mut hasher);
        glyph.height.hash(&mut hasher);
        glyph.style.hash(&mut hasher);
        glyph.draw_mode.hash(&mut hasher);
        glyph.bno.hash(&mut hasher);
    }
    hasher.finish()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FaceFallback {
    None,

    Name(Vec<u8>),
}

fn font_source_summary(source: &FontSource, elapsed_ms: u128) -> String {
    let head = format!(
        "[font] system fonts: {} faces enumerated in {elapsed_ms}ms",
        source.len()
    );
    match source.default_face() {
        Ok(face) => format!(
            "{head}; engine default family \"{}\" -> {}",
            source.default_family_hit().unwrap_or("<unresolved>"),
            source.describe_face(face)
        ),
        Err(_) => format!(
            "{head}; none of the engine default families is installed: {}",
            ENGINE_DEFAULT_FAMILIES.join(", ")
        ),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FaceKey {
    Name(Vec<u8>),

    No(i64),

    Default,
}

impl FaceKey {
    fn of_style(style: &yu_gfx::TextStyle) -> Self {
        if let Some(name) = &style.name {
            FaceKey::Name(name.clone())
        } else if let Some(no) = style.font_no {
            FaceKey::No(no)
        } else {
            FaceKey::Default
        }
    }

    fn describe(&self) -> String {
        match self {
            FaceKey::Name(bytes) => {
                let text: String = cp932::decode(bytes).chars.into_iter().collect();
                format!("NAME=\"{text}\"")
            }
            FaceKey::No(no) => format!("NO={no}"),
            FaceKey::Default => "Default(script gave no font)".to_string(),
        }
    }
}

fn text_trace() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("YU_TEXT_TRACE").is_some())
}

#[derive(Clone)]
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
