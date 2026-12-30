use std::collections::BTreeMap;
use std::collections::HashMap;
use std::io::Read;
use std::io::Write;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::PoisonError;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::face::FaceId;
use crate::image::GlyphBitmap;
use crate::raster::RasterParams;
use crate::raster::Rasterizer;
use crate::source::FontSource;
use crate::style::AaMode;
use crate::style::Italic;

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

struct GroupBuilder {
    style: SheetStyle,
    family: String,
    face: FaceId,
    rasterizer: Rasterizer,
    glyphs: BTreeMap<char, GlyphBitmap>,
}

#[derive(Default)]
pub struct GlyphSheetBuilder {
    families: Vec<SheetFamily>,
    groups: Vec<GroupBuilder>,
}

impl GlyphSheetBuilder {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn group(&mut self, source: &FontSource, face: FaceId, style: SheetStyle) -> Option<usize> {
        let (sx, sy) = (style.sx, style.sy);
        if sx == 0 || sy == 0 || sx > MAX_SIZE || sy > MAX_SIZE {
            return None;
        }
        let entry = source.catalog().iter().find(|entry| entry.face == face)?;
        let family = entry.name.clone();
        if let Some(index) = self
            .groups
            .iter()
            .position(|group| group.family == family && group.style == style)
        {
            return Some(index);
        }
        if !self.families.iter().any(|known| known.name == family) {
            let (units_per_em, ascender) = source.face_metrics(face).unwrap_or((0, 0));
            self.families.push(SheetFamily {
                name: family.clone(),
                units_per_em,
                ascender,
            });
        }
        self.groups.push(GroupBuilder {
            style,
            family,
            face,
            rasterizer: Rasterizer::new(),
            glyphs: BTreeMap::new(),
        });
        Some(self.groups.len() - 1)
    }

    pub fn add(&mut self, source: &FontSource, group: usize, ch: char) -> bool {
        let group = &mut self.groups[group];
        let mut params = RasterParams::new(group.style.sx, group.style.sy);
        params.bold = group.style.bold;
        match group.rasterizer.rasterize(source, group.face, ch, params) {
            Ok(bitmap) if bitmap.is_empty() => false,
            Ok(bitmap) => {
                group.glyphs.insert(ch, bitmap);
                true
            }
            Err(_diag) => false,
        }
    }

    pub fn finish(self) -> GlyphSheet {
        let mut blocks = BlockWriter::default();
        let mut placed: Vec<Vec<(char, (u32, u32))>> = Vec::with_capacity(self.groups.len());
        for group in &self.groups {
            let mut entries = Vec::with_capacity(group.glyphs.len());
            for (ch, bitmap) in &group.glyphs {
                entries.push((*ch, blocks.push(&bitmap.coverage)));
            }
            placed.push(entries);
        }
        blocks.flush();

        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&(self.families.len() as u32).to_le_bytes());
        for family in &self.families {
            write_str(&mut out, &family.name);
            out.extend_from_slice(&family.units_per_em.to_le_bytes());
            out.extend_from_slice(&family.ascender.to_le_bytes());
        }
        out.extend_from_slice(&(blocks.table.len() as u32).to_le_bytes());
        for entry in &blocks.table {
            out.extend_from_slice(&entry.raw_len.to_le_bytes());
            out.extend_from_slice(&entry.offset.to_le_bytes());
            out.extend_from_slice(&entry.comp_len.to_le_bytes());
        }
        out.extend_from_slice(&(self.groups.len() as u32).to_le_bytes());
        for (group, entries) in self.groups.iter().zip(&placed) {
            write_str(&mut out, &group.family);
            out.extend_from_slice(&group.style.sx.to_le_bytes());
            out.extend_from_slice(&group.style.sy.to_le_bytes());
            out.push(u8::from(group.style.bold));
            out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
            for ((ch, bitmap), (_, (block, offset))) in group.glyphs.iter().zip(entries) {
                out.extend_from_slice(&(*ch as u32).to_le_bytes());
                out.extend_from_slice(&u16::try_from(bitmap.width).unwrap_or(u16::MAX).to_le_bytes());
                out.extend_from_slice(&u16::try_from(bitmap.height).unwrap_or(u16::MAX).to_le_bytes());
                out.extend_from_slice(&(bitmap.bearing_x as i16).to_le_bytes());
                out.extend_from_slice(&(bitmap.bearing_y as i16).to_le_bytes());
                out.extend_from_slice(&bitmap.advance.to_le_bytes());
                out.extend_from_slice(&block.to_le_bytes());
                out.extend_from_slice(&offset.to_le_bytes());
            }
        }
        out.extend_from_slice(&blocks.payload);
        GlyphSheet::parse(SheetBytes::new(out)).expect("freshly built glyph sheet")
    }
}

#[derive(Default)]
struct BlockWriter {
    table: Vec<BlockEntry>,
    payload: Vec<u8>,
    current: Vec<u8>,
}

impl BlockWriter {
    fn push(&mut self, coverage: &[u8]) -> (u32, u32) {
        if !self.current.is_empty() && self.current.len() + coverage.len() > BLOCK_TARGET_BYTES {
            self.flush();
        }
        let placed = (self.table.len() as u32, self.current.len() as u32);
        self.current.extend_from_slice(coverage);
        placed
    }

    fn flush(&mut self) {
        if self.current.is_empty() {
            return;
        }
        let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        encoder.write_all(&self.current).expect("compress glyph block");
        let compressed = encoder.finish().expect("finish glyph block");
        self.table.push(BlockEntry {
            raw_len: self.current.len() as u32,
            offset: self.payload.len() as u32,
            comp_len: compressed.len() as u32,
        });
        self.payload.extend_from_slice(&compressed);
        self.current.clear();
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

struct CachedBlock {
    data: Arc<[u8]>,
    last_use: u64,
}

#[derive(Default)]
struct BlockCache {
    entries: HashMap<u32, CachedBlock>,
    bytes: usize,
    budget: usize,
    clock: u64,
    decompressions: u64,
}

pub struct GlyphSheet {
    bytes: SheetBytes,
    families: Vec<SheetFamily>,
    blocks: Vec<BlockEntry>,
    payload_start: usize,
    groups: Vec<SheetGroup>,
    cache: Mutex<BlockCache>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SheetSummary {
    pub families: Vec<String>,
    pub groups: usize,
    pub glyphs: usize,
    pub byte_len: usize,
    pub index_bytes: usize,
    pub blocks: usize,
    pub styles: Vec<SheetStyle>,
}

struct SheetIndex {
    families: Vec<SheetFamily>,
    blocks: Vec<BlockEntry>,
    payload_start: usize,
    groups: Vec<SheetGroup>,
}

impl GlyphSheet {
    pub fn parse(bytes: SheetBytes) -> Result<Self, Diag> {
        Self::with_block_budget(bytes, DEFAULT_BLOCK_BUDGET_BYTES)
    }

    pub fn with_block_budget(bytes: SheetBytes, budget_bytes: usize) -> Result<Self, Diag> {
        let index = Self::index(bytes.as_slice())?;
        let cache = BlockCache {
            budget: budget_bytes,
            ..BlockCache::default()
        };
        Ok(Self {
            bytes,
            families: index.families,
            blocks: index.blocks,
            payload_start: index.payload_start,
            groups: index.groups,
            cache: Mutex::new(cache),
        })
    }

    pub fn peek(bytes: &[u8]) -> Result<SheetSummary, Diag> {
        let index = Self::index(bytes)?;
        Ok(summarize(&index, bytes.len()))
    }

    pub fn set_block_budget(&mut self, budget_bytes: usize) {
        self.cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .set_budget(budget_bytes);
    }

    fn index(bytes: &[u8]) -> Result<SheetIndex, Diag> {
        let mut reader = Reader { bytes, pos: 0 };
        if reader.take(4)? != MAGIC {
            return Err(bad("glyph sheet magic mismatch"));
        }
        let family_count = reader.u32()?;
        let mut families = Vec::with_capacity(capped(family_count, reader.remaining() / FAMILY_BYTES));
        for _ in 0..family_count {
            let name = reader.str()?;
            let units_per_em = reader.u16()?;
            let ascender = reader.i16()?;
            families.push(SheetFamily {
                name,
                units_per_em,
                ascender,
            });
        }
        let block_count = reader.u32()?;
        let mut blocks = Vec::with_capacity(capped(block_count, reader.remaining() / BLOCK_ENTRY_BYTES));
        for _ in 0..block_count {
            let entry = BlockEntry {
                raw_len: reader.u32()?,
                offset: reader.u32()?,
                comp_len: reader.u32()?,
            };
            if entry.raw_len as usize > MAX_BLOCK_RAW_BYTES {
                return Err(bad("glyph sheet block size"));
            }
            blocks.push(entry);
        }
        let group_count = reader.u32()?;
        let mut groups = Vec::with_capacity(capped(group_count, reader.remaining() / GROUP_BYTES));
        for _ in 0..group_count {
            let family = reader.str()?;
            let style = SheetStyle {
                sx: reader.u16()?,
                sy: reader.u16()?,
                bold: reader.u8()? != 0,
            };
            let glyph_count = reader.u32()?;
            let mut glyphs = Vec::with_capacity(capped(glyph_count, reader.remaining() / GLYPH_ENTRY_BYTES));
            for _ in 0..glyph_count {
                let ch = char::from_u32(reader.u32()?).ok_or_else(|| bad("glyph sheet code point"))?;
                let width = u32::from(reader.u16()?);
                let height = u32::from(reader.u16()?);
                let bearing_x = i32::from(reader.i16()?);
                let bearing_y = i32::from(reader.i16()?);
                let advance = reader.i32()?;
                let block = reader.u32()?;
                let offset = reader.u32()?;
                let entry = *blocks
                    .get(block as usize)
                    .ok_or_else(|| bad("glyph sheet block reference"))?;
                let end = offset as usize + width as usize * height as usize;
                if end > entry.raw_len as usize || end < offset as usize {
                    return Err(bad("glyph sheet coverage range"));
                }
                glyphs.push(SheetGlyph {
                    ch,
                    width,
                    height,
                    bearing_x,
                    bearing_y,
                    advance,
                    block,
                    offset,
                });
            }
            if glyphs.windows(2).any(|pair| pair[0].ch >= pair[1].ch) {
                glyphs.sort_by_key(|glyph| glyph.ch);
            }
            groups.push(SheetGroup { family, style, glyphs });
        }
        let payload_start = reader.pos;
        let payload_len = bytes.len() - payload_start;
        for entry in &blocks {
            let end = entry.offset as usize + entry.comp_len as usize;
            if end > payload_len {
                return Err(bad("glyph sheet block range"));
            }
        }
        Ok(SheetIndex {
            families,
            blocks,
            payload_start,
            groups,
        })
    }

    fn block(&self, index: u32) -> Option<Arc<[u8]>> {
        let entry = *self.blocks.get(index as usize)?;
        let bytes = self.bytes.as_slice();
        let start = self.payload_start + entry.offset as usize;
        let compressed = bytes.get(start..start + entry.comp_len as usize)?;
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        cache.clock += 1;
        let clock = cache.clock;
        if let Some(hit) = cache.entries.get_mut(&index) {
            hit.last_use = clock;
            return Some(Arc::clone(&hit.data));
        }
        let mut raw = Vec::with_capacity(entry.raw_len as usize);
        flate2::read::ZlibDecoder::new(compressed).read_to_end(&mut raw).ok()?;
        if raw.len() != entry.raw_len as usize {
            return None;
        }
        cache.decompressions += 1;
        let data: Arc<[u8]> = raw.into();
        cache.bytes += data.len();
        cache.entries.insert(
            index,
            CachedBlock {
                data: Arc::clone(&data),
                last_use: clock,
            },
        );
        cache.evict();
        Some(data)
    }

    #[must_use]
    pub fn families(&self) -> &[SheetFamily] {
        &self.families
    }

    #[must_use]
    pub fn group_count(&self) -> usize {
        self.groups.len()
    }

    #[must_use]
    pub fn glyph_count(&self) -> usize {
        self.groups.iter().map(|group| group.glyphs.len()).sum()
    }

    pub fn byte_len(&self) -> usize {
        self.bytes.as_slice().len()
    }

    #[must_use]
    pub fn styles(&self) -> Vec<SheetStyle> {
        let mut styles: Vec<SheetStyle> = self.groups.iter().map(|group| group.style).collect();
        styles.sort();
        styles.dedup();
        styles
    }

    #[must_use]
    pub fn block_cache_bytes(&self) -> usize {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner).bytes
    }

    #[must_use]
    pub fn block_decompressions(&self) -> u64 {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner).decompressions
    }

    #[must_use]
    pub fn lookup(&self, family: &str, style: SheetStyle, ch: char) -> Option<GlyphBitmap> {
        let glyph = self.group(family, style)?.find(ch)?;
        let block = self.block(glyph.block)?;
        let len = glyph.width as usize * glyph.height as usize;
        Some(GlyphBitmap {
            width: glyph.width,
            height: glyph.height,
            bearing_x: glyph.bearing_x,
            bearing_y: glyph.bearing_y,
            advance: glyph.advance,
            coverage: block[glyph.offset as usize..][..len].to_vec(),
        })
    }

    #[must_use]
    pub fn lookup_any_family(&self, family: &str, style: SheetStyle, ch: char) -> Option<(&str, GlyphBitmap)> {
        let group = self.resolve(family, style, ch)?;
        let bitmap = self.lookup(&group.family, style, ch)?;
        Some((group.family.as_str(), bitmap))
    }

    #[must_use]
    pub fn contains(&self, family: &str, style: SheetStyle, ch: char) -> bool {
        self.resolve(family, style, ch).is_some()
    }

    pub(crate) fn covers(&self, family: &str, style: SheetStyle, ch: char) -> bool {
        self.contains(family, style, ch)
    }

    fn group(&self, family: &str, style: SheetStyle) -> Option<&SheetGroup> {
        self.groups
            .iter()
            .find(|group| group.family == family && group.style == style)
    }

    fn resolve(&self, family: &str, style: SheetStyle, ch: char) -> Option<&SheetGroup> {
        let styled = || self.groups.iter().filter(|group| group.style == style);
        let has_glyph = |group: &&SheetGroup| group.find(ch).is_some();
        styled()
            .find(|group| group.family == family && has_glyph(group))
            .or_else(|| styled().find(has_glyph))
    }

    #[must_use]
    pub fn to_bytes(&self) -> &[u8] {
        self.bytes.as_slice()
    }
}

impl BlockCache {
    fn set_budget(&mut self, budget: usize) {
        self.budget = budget;
        self.evict();
    }

    fn evict(&mut self) {
        while self.bytes > self.budget && self.entries.len() > 1 {
            let Some((&victim, _)) = self.entries.iter().min_by_key(|(_, block)| block.last_use) else {
                break;
            };
            if let Some(removed) = self.entries.remove(&victim) {
                self.bytes = self.bytes.saturating_sub(removed.data.len());
            }
        }
    }
}

fn summarize(index: &SheetIndex, byte_len: usize) -> SheetSummary {
    let mut styles: Vec<SheetStyle> = index.groups.iter().map(|group| group.style).collect();
    styles.sort();
    styles.dedup();
    SheetSummary {
        families: index.families.iter().map(|family| family.name.clone()).collect(),
        groups: index.groups.len(),
        glyphs: index.groups.iter().map(|group| group.glyphs.len()).sum(),
        byte_len,
        index_bytes: index.payload_start,
        blocks: index.blocks.len(),
        styles,
    }
}

static GLOBAL_HITS: AtomicU64 = AtomicU64::new(0);
static GLOBAL_MISSES: AtomicU64 = AtomicU64::new(0);

#[must_use]
pub fn sheet_hits() -> u64 {
    GLOBAL_HITS.load(Ordering::Relaxed)
}

#[must_use]
pub fn sheet_misses() -> u64 {
    GLOBAL_MISSES.load(Ordering::Relaxed)
}

pub(crate) fn bump_global_hits() {
    GLOBAL_HITS.fetch_add(1, Ordering::Relaxed);
}

pub(crate) fn sheet_bitmap(
    sheet: &GlyphSheet,
    family: &str,
    style: SheetStyle,
    ch: char,
    aa: AaMode,
) -> Option<GlyphBitmap> {
    let mut bitmap = sheet.lookup_any_family(family, style, ch)?.1;
    if aa == AaMode::None {
        for value in &mut bitmap.coverage {
            if *value < 64 {
                *value = 0;
            }
        }
    }
    Some(bitmap)
}

pub(crate) fn sheet_eligible(italic: Italic) -> bool {
    italic == Italic::None
}

fn bad(detail: &str) -> Diag {
    Diag::fatal(code::font::BAD_FACE, Boundary::Data).with_detail(detail)
}

fn capped(count: u32, budget: usize) -> usize {
    (count as usize).min(budget)
}

fn write_str(out: &mut Vec<u8>, value: &str) {
    out.extend_from_slice(&(value.len() as u16).to_le_bytes());
    out.extend_from_slice(value.as_bytes());
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn remaining(&self) -> usize {
        self.bytes.len() - self.pos
    }

    fn take(&mut self, len: usize) -> Result<&[u8], Diag> {
        let end = self.pos.checked_add(len).ok_or_else(|| bad("glyph sheet length"))?;
        let slice = self
            .bytes
            .get(self.pos..end)
            .ok_or_else(|| bad("glyph sheet truncated"))?;
        self.pos = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, Diag> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, Diag> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().expect("two bytes")))
    }

    fn i16(&mut self) -> Result<i16, Diag> {
        Ok(i16::from_le_bytes(self.take(2)?.try_into().expect("two bytes")))
    }

    fn u32(&mut self) -> Result<u32, Diag> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().expect("four bytes")))
    }

    fn i32(&mut self) -> Result<i32, Diag> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().expect("four bytes")))
    }

    fn str(&mut self) -> Result<String, Diag> {
        let len = self.u16()? as usize;
        let bytes = self.take(len)?;
        core::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|_| bad("glyph sheet family name"))
    }
}

pub fn record_sheet_miss(family: &str, style: SheetStyle, ch: char) {
    use std::sync::OnceLock;

    GLOBAL_MISSES.fetch_add(1, Ordering::Relaxed);
    static TARGET: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
    let target = TARGET.get_or_init(|| std::env::var_os("YU_GLYPH_STYLES_LOG").map(std::path::PathBuf::from));
    let Some(path) = target else {
        return;
    };
    let line = format!(
        "{}\t{}\t{}\t{}\t{}\tU+{:04X}",
        family,
        style.sx,
        style.sy,
        u8::from(style.bold),
        ch,
        ch as u32
    );
    static SEEN: OnceLock<Mutex<std::collections::BTreeSet<String>>> = OnceLock::new();
    let seen = SEEN.get_or_init(|| Mutex::new(std::collections::BTreeSet::new()));
    let Ok(mut seen) = seen.lock() else {
        return;
    };
    if !seen.insert(line.clone()) {
        return;
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{line}");
    }
}
