use std::collections::HashMap;
use std::io::Read;
use std::io::Write;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::PoisonError;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use yu_diag::Diag;

use crate::image::GlyphBitmap;
use crate::sheet::BLOCK_ENTRY_BYTES;
use crate::sheet::BlockEntry;
use crate::sheet::DEFAULT_BLOCK_BUDGET_BYTES;
use crate::sheet::FAMILY_BYTES;
use crate::sheet::GLYPH_ENTRY_BYTES;
use crate::sheet::GROUP_BYTES;
use crate::sheet::MAGIC;
use crate::sheet::MAX_BLOCK_RAW_BYTES;
use crate::sheet::SheetBytes;
use crate::sheet::SheetFamily;
use crate::sheet::SheetGlyph;
use crate::sheet::SheetGroup;
use crate::sheet::SheetStyle;
use crate::sheet::bad;
use crate::style::AaMode;
use crate::style::Italic;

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
    hits: u64,
}

pub struct GlyphSheet {
    bytes: SheetBytes,
    families: Vec<SheetFamily>,
    blocks: Vec<BlockEntry>,
    payload_start: usize,
    groups: Vec<SheetGroup>,
    cache: Mutex<BlockCache>,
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
        if let Some(data) = cache.entries.get_mut(&index).map(|hit| {
            hit.last_use = clock;
            Arc::clone(&hit.data)
        }) {
            cache.hits += 1;
            return Some(data);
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
    pub fn block_cache_stats(&self) -> (u64, u64, usize) {
        let cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        (cache.hits, cache.decompressions, cache.entries.len())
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

fn capped(count: u32, budget: usize) -> usize {
    (count as usize).min(budget)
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
