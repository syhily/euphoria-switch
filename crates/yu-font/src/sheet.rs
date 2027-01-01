mod build;
mod read;

use std::sync::Arc;

pub use build::GlyphSheetBuilder;
pub use read::GlyphSheet;
pub use read::SheetSummary;
pub(crate) use read::bump_global_hits;
pub use read::record_sheet_miss;
pub(crate) use read::sheet_bitmap;
pub(crate) use read::sheet_eligible;
pub use read::sheet_hits;
pub use read::sheet_misses;
use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;

const MAGIC: &[u8; 4] = b"YUGS";
const MAX_SIZE: u16 = 0x100;
const FAMILY_BYTES: usize = 6;
const BLOCK_ENTRY_BYTES: usize = 12;
const GROUP_BYTES: usize = 11;
const GLYPH_ENTRY_BYTES: usize = 24;
const BLOCK_TARGET_BYTES: usize = 64 * 1024;
const MAX_BLOCK_RAW_BYTES: usize = BLOCK_TARGET_BYTES + MAX_SIZE as usize * MAX_SIZE as usize;
const DEFAULT_BLOCK_BUDGET_BYTES: usize = 6 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct SheetStyle {
    pub sx: u16,
    pub sy: u16,
    pub bold: bool,
}

impl SheetStyle {
    #[must_use]
    pub fn square(size: u16, bold: bool) -> Self {
        Self {
            sx: size,
            sy: size,
            bold,
        }
    }

    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let (dims, bold) = match text.strip_suffix(['b', 'B']) {
            Some(rest) => (rest, true),
            None => (text, false),
        };
        let (sx, sy) = match dims.split_once(['x', 'X', '*']) {
            Some((sx, sy)) => (sx.parse().ok()?, sy.parse().ok()?),
            None => {
                let size = dims.parse().ok()?;
                (size, size)
            }
        };
        let style = Self { sx, sy, bold };
        (sx != 0 && sy != 0 && sx <= MAX_SIZE && sy <= MAX_SIZE).then_some(style)
    }
}

impl std::str::FromStr for SheetStyle {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text).ok_or_else(|| format!("bad glyph style {text:?}: expected SIZE, SIZExSIZE or SIZExSIZEb"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetFamily {
    pub name: String,
    pub units_per_em: u16,
    pub ascender: i16,
}

#[derive(Clone)]
pub struct SheetBytes(Arc<dyn AsRef<[u8]> + Send + Sync>);

impl SheetBytes {
    pub fn new(bytes: impl AsRef<[u8]> + Send + Sync + 'static) -> Self {
        Self(Arc::new(bytes))
    }

    #[must_use]
    pub fn as_slice(&self) -> &[u8] {
        self.0.as_ref().as_ref()
    }
}

impl std::fmt::Debug for SheetBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SheetBytes")
            .field("len", &self.as_slice().len())
            .finish()
    }
}

impl From<Vec<u8>> for SheetBytes {
    fn from(bytes: Vec<u8>) -> Self {
        Self::new(bytes)
    }
}

impl From<Arc<Vec<u8>>> for SheetBytes {
    fn from(bytes: Arc<Vec<u8>>) -> Self {
        Self(bytes)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BlockEntry {
    raw_len: u32,
    offset: u32,
    comp_len: u32,
}

#[derive(Clone, Copy)]
struct SheetGlyph {
    ch: char,
    width: u32,
    height: u32,
    bearing_x: i32,
    bearing_y: i32,
    advance: i32,
    block: u32,
    offset: u32,
}

struct SheetGroup {
    family: String,
    style: SheetStyle,
    glyphs: Vec<SheetGlyph>,
}

impl SheetGroup {
    fn find(&self, ch: char) -> Option<&SheetGlyph> {
        self.glyphs
            .binary_search_by(|glyph| glyph.ch.cmp(&ch))
            .ok()
            .map(|index| &self.glyphs[index])
    }
}

fn bad(detail: &str) -> Diag {
    Diag::fatal(code::font::BAD_FACE, Boundary::Data).with_detail(detail)
}
