use std::collections::BTreeMap;
use std::io::Write;

use crate::face::FaceId;
use crate::image::GlyphBitmap;
use crate::raster::RasterParams;
use crate::raster::Rasterizer;
use crate::sheet::BLOCK_TARGET_BYTES;
use crate::sheet::BlockEntry;
use crate::sheet::GlyphSheet;
use crate::sheet::MAGIC;
use crate::sheet::MAX_SIZE;
use crate::sheet::SheetBytes;
use crate::sheet::SheetFamily;
use crate::sheet::SheetStyle;
use crate::source::FontSource;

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

fn write_str(out: &mut Vec<u8>, value: &str) {
    out.extend_from_slice(&(value.len() as u16).to_le_bytes());
    out.extend_from_slice(value.as_bytes());
}
