mod text_style;

pub use text_style::TextStyle;
use yu_format::Codec;

use crate::layer::LayerId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextStroke {
    pub color: u32,

    pub width: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextGlyphStyle {
    pub fg: u32,
    pub bg: u32,
    pub antialias: bool,
    pub gradation: u8,
    pub bold: bool,
}

impl Default for TextGlyphStyle {
    fn default() -> Self {
        Self {
            fg: 0x00ff_ffff,
            bg: 0x00ff_ffff,
            antialias: true,
            gradation: 0,
            bold: false,
        }
    }
}

const DEFAULT_FONT_SIZE: i64 = 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextFontRequest {
    Name(Vec<u8>),

    No(i64),

    Default,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlyphAtlasRef {
    pub key: Vec<u8>,

    pub version: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextRun {
    pub id: LayerId,

    pub bytes: Vec<u8>,

    pub flags: Option<Vec<u8>>,

    pub style: TextStyle,

    pub origin: Option<(i64, i64)>,

    pub atlas: Option<GlyphAtlasRef>,

    pub frame: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextGlyph {
    pub bytes: smallvec::SmallVec<[u8; 4]>,

    pub codec: yu_format::Codec,

    pub full: bool,

    pub x: i64,

    pub y: i64,

    pub width: i16,
    pub height: i16,

    pub style: TextGlyphStyle,

    pub draw_mode: u8,

    pub bno: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextLayoutFrame {
    pub target: Option<LayerId>,

    pub origin: (i64, i64),

    pub style: TextStyle,

    pub glyphs: Vec<TextGlyph>,

    pub line_height: i64,

    pub chars: usize,

    pub flags_source: TextFlagsSource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextFlagsSource {
    TextFlag,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextDraw {
    pub target: LayerId,

    pub bytes: Vec<u8>,

    pub codec: yu_format::Codec,

    pub x: i64,

    pub y: i64,

    pub style: TextStyle,

    pub set: i64,

    pub bno: Option<i64>,

    pub image: Option<TextImage>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TextImage {
    pub asset: Vec<u8>,

    pub cell: Option<(u32, u32, u32, u32)>,

    pub width: u32,
    pub height: u32,

    pub tint: Option<u32>,
}

impl TextDraw {
    pub fn composite_offsets(&self) -> ([(i32, i32); 9], usize) {
        let mut out = [(0i32, 0i32); 9];
        if self.set == 0 {
            return (out, 1);
        }
        if self.set < 11 {
            let step = self.set.max(1) as i32;
            let mut n = 0;
            for dx in [step, 0, -step] {
                for dy in [-step, 0, step] {
                    out[n] = (dx, dy);
                    n += 1;
                }
            }
            return (out, n);
        }
        let d = (self.set - 10) as i32;
        out[0] = (d, 0);
        out[1] = (0, d);
        out[2] = (d, d);
        (out, 3)
    }

    pub fn composite_passes(&self) -> u32 {
        self.composite_offsets().1 as u32
    }

    #[must_use]
    pub fn fingerprint(&self) -> u64 {
        use std::hash::Hash;
        use std::hash::Hasher;
        let mut h = rustc_hash::FxHasher::default();
        self.bytes.hash(&mut h);
        self.codec.hash(&mut h);
        self.x.hash(&mut h);
        self.y.hash(&mut h);
        self.set.hash(&mut h);
        self.bno.hash(&mut h);
        self.style.hash(&mut h);
        self.image.hash(&mut h);
        h.finish()
    }

    pub fn dedup_key(&self) -> TextDrawKey {
        TextDrawKey {
            bytes: self.bytes.clone(),
            codec: self.codec,
            x: self.x,
            y: self.y,
            set: self.set,
            bno: self.bno,
            style: self.style.clone(),
            image: self.image.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TextDrawKey {
    bytes: Vec<u8>,
    codec: Codec,
    x: i64,
    y: i64,
    set: i64,
    bno: Option<i64>,
    style: TextStyle,
    image: Option<TextImage>,
}

impl TextDrawKey {
    #[must_use]
    pub fn matches_draw(&self, draw: &TextDraw) -> bool {
        self.bytes == draw.bytes
            && self.codec == draw.codec
            && self.x == draw.x
            && self.y == draw.y
            && self.set == draw.set
            && self.bno == draw.bno
            && self.style == draw.style
            && self.image == draw.image
    }
}

pub const MAX_TEXT_DRAWS_PER_LAYER: usize = 16_384;
