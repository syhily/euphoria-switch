use yu_format::Codec;

use crate::layer::LayerId;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TextStyle {
    pub name: Option<Vec<u8>>,

    pub font_no: Option<i64>,

    pub color: u32,

    pub color2: Option<u32>,

    pub size_x: i64,

    pub size_y: i64,

    pub bold: bool,

    pub antialias: bool,

    pub draw_mode: i64,

    pub gradation: i64,

    pub rotation: i64,

    pub line_spacing: Option<i64>,

    pub stroke: Option<TextStroke>,
}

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

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            name: None,
            font_no: None,
            color: 0x00ff_ffff,
            color2: Some(0x00ff_ffff),
            size_x: DEFAULT_FONT_SIZE,
            size_y: DEFAULT_FONT_SIZE,
            bold: false,
            antialias: true,
            draw_mode: 0,
            gradation: 1,
            rotation: 0,
            line_spacing: None,
            stroke: None,
        }
    }
}

impl TextStyle {
    pub fn clamp(&mut self) {
        self.color &= 0x00ff_ffff;
        if let Some(c) = &mut self.color2 {
            *c &= 0x00ff_ffff;
        }
        self.size_x = self.size_x.clamp(0, 0x100);
        self.size_y = self.size_y.clamp(0, 0x100);
        self.gradation = self.gradation.clamp(0, 8);
        self.rotation = self.rotation.clamp(0, 8);
        self.draw_mode = self.draw_mode.clamp(0, 1);
    }

    pub fn cell_width(&self, full: bool) -> i64 {
        let sx = if self.size_x == 0 {
            DEFAULT_FONT_SIZE
        } else {
            self.size_x
        };
        if full {
            sx
        } else {
            sx / 2
        }
    }

    pub fn line_height(&self) -> i64 {
        if let Some(v) = self.line_spacing {
            return v;
        }
        if self.size_y == 0 {
            20
        } else {
            self.size_y
        }
    }

    pub fn font_request(&self) -> TextFontRequest {
        if let Some(name) = &self.name {
            TextFontRequest::Name(name.clone())
        } else if let Some(no) = self.font_no {
            TextFontRequest::No(no)
        } else {
            TextFontRequest::Default
        }
    }
}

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
            // The blit order of `0x405544` (`bno_command_vectors.json` `outline.coordinates`):
            // x runs +d, 0, −d and y runs −d, 0, +d inside it, so the fill cell is the fifth
            // pass and the four passes after it are (0,+d), (−d,−d), (−d,0), (−d,+d).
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
        use std::hash::{Hash, Hasher};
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

#[cfg(test)]
mod tests {
    use super::*;

    fn style() -> TextStyle {
        TextStyle {
            size_x: 12,
            size_y: 12,
            ..TextStyle::default()
        }
    }

    /// `reverse/evidence/bno_command_vectors.json` `outline` (real `CGACT[TEXT]` with SET=1 on an
    /// 8×8 cell): nine blits in the recorded order, the fill cell fifth.
    #[test]
    fn outline_pass_order_matches_the_0474_blits() {
        use crate::test_evidence::{get, int, rows};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/bno_command_vectors.flat.tsv"
        ));
        let recorded: Vec<(i32, i32)> = get(&evidence, "outline.coordinates")
            .trim()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .split("],[")
            .map(|pair| {
                let (x, y) = pair.split_once(',').expect("pair");
                (
                    x.trim().parse::<u32>().unwrap() as i32,
                    y.trim().parse::<u32>().unwrap() as i32,
                )
            })
            .collect();
        let mut d = TextDraw {
            target: LayerId::new(b"T".to_vec()),
            bytes: vec![b'A'],
            codec: yu_format::Codec::Cp932,
            x: 0,
            y: 0,
            style: style(),
            set: 1,
            bno: None,
            image: None,
        };
        let (off, n) = d.composite_offsets();
        assert_eq!(n, 9);
        assert_eq!(
            &off[..9],
            &recorded[..],
            "x runs +1, 0, -1; y runs -1, 0, +1 inside it"
        );
        assert_eq!(int(get(&evidence, "outline.blit_calls")), 9);
        assert_eq!(int(get(&evidence, "outline.changed_count")), 64);
        assert_eq!(
            get(&evidence, "default_drawmode0_full_cell.default_address").trim_matches('"'),
            "0x45c1cb"
        );
        assert_eq!(int(get(&evidence, "two_glyph_advance.advance")), 8);
        assert_eq!(int(get(&evidence, "two_glyph_advance.blit_calls")), 2);
    }

    /// `bno_command_vectors_game.json` against the SDK run: the default full-cell draw, the
    /// optional ink-only mode, the whole-cell rejection at the right edge, the negative-x clamp,
    /// the 3x3 outline and the two-glyph advance are identical on the game build (rasterizer
    /// `0x43d4c8 -> 0x43e1a4`, cell blits `0x405d88/0x4078f0 -> 0x4060d0/0x407c3c`; the
    /// font-struct fields +0x1000, witnessed by the CGACT entry and the FONT handler).
    #[test]
    fn bno_command_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/bno_command_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/bno_command_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/bno_command_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "6");
        assert_eq!(get(&diff, "twins.raster"), "\"0x43e1a4\"");
    }

    #[test]
    fn composite_passes_follow_rea_branches() {
        let mut d = TextDraw {
            target: LayerId::new(b"T".to_vec()),
            bytes: vec![b'A'],
            codec: yu_format::Codec::Cp932,
            x: 0,
            y: 0,
            style: style(),
            set: 0,
            bno: None,
            image: None,
        };

        assert_eq!(d.composite_passes(), 1);
        let (off, n) = d.composite_offsets();
        assert_eq!((n, off[0]), (1, (0, 0)));

        d.set = 1;
        assert_eq!(d.composite_passes(), 9);
        let (off, n) = d.composite_offsets();
        assert_eq!(n, 9);
        assert!(off[..9].contains(&(-1, -1)));
        assert!(off[..9].contains(&(0, 0)));
        assert!(off[..9].contains(&(1, 1)));

        d.set = 10;
        assert_eq!(d.composite_passes(), 9);
        let (off, _) = d.composite_offsets();
        assert!(off[..9].contains(&(-10, 10)));

        d.set = 11;
        assert_eq!(d.composite_passes(), 3);
        let (off, n) = d.composite_offsets();
        assert_eq!(n, 3);
        assert_eq!((off[0], off[1], off[2]), ((1, 0), (0, 1), (1, 1)));
    }
}
