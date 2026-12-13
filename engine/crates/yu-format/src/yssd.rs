use std::io::{Read, Write};

use crate::code;
use crate::container::{read_header, truncated, u16_at, u32_at};
use yu_log::{Boundary, Diag};

pub const MAGIC: [u8; 4] = *b"YSSD";

pub const DEFAULT_OFFSET_TABLE_LEN: u32 = 0x400;

pub const DEFAULT_TABLE_END: usize = 0x10 + DEFAULT_OFFSET_TABLE_LEN as usize * 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YssdLayout {
    Modern,
    Legacy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YssdEntry {
    pub dno: u32,

    pub btype: u8,

    pub strict: u8,

    pub var_id: u16,

    pub ulen: u32,

    pub compressed: Vec<u8>,

    pub raw: Option<Vec<u8>>,
}

impl YssdEntry {
    pub fn decompress(&self, origin: &[u8]) -> Result<Vec<u8>, Diag> {
        if let Some(raw) = &self.raw {
            return Ok(raw.clone());
        }
        decompress_payload(&self.compressed, self.ulen, origin, self.dno)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YssdSave {
    pub version: u32,

    pub layout: YssdLayout,

    pub entries: Vec<YssdEntry>,

    index: std::collections::BTreeMap<u32, u16>,
}

impl YssdSave {
    pub fn parse(buf: &[u8], origin: &[u8]) -> Result<Self, Diag> {
        let header = read_header(buf, origin, &MAGIC)?;

        let capacity = header.word0c as usize;
        if capacity == 0 {
            return Self::parse_legacy(&header, buf, origin);
        }

        if capacity > usize::from(u16::MAX) + 1 {
            return Err(Diag::fatal(code::LIMIT, Boundary::Format)
                .at_data(origin, 0x0c)
                .with_detail(format!(
                    "YSSD offset table capacity {capacity:#x} exceeds the 16-bit block slot cap"
                )));
        }
        let table_end = capacity
            .checked_mul(4)
            .and_then(|bytes| 0x10usize.checked_add(bytes))
            .ok_or_else(|| {
                Diag::fatal(code::LIMIT, Boundary::Format)
                    .at_data(origin, 0x0c)
                    .with_detail(format!(
                        "YSSD offset table capacity {capacity:#x} overflows the table length"
                    ))
            })?;
        if buf.len() < table_end {
            return Err(truncated(
                origin,
                table_end,
                buf.len(),
                "YSSD header + offset table",
            ));
        }
        let mut entries = Vec::new();
        let mut index: std::collections::BTreeMap<u32, u16> = Default::default();

        let block_count = header.word08 as usize;
        let mut at = table_end;
        for i in 0..block_count {
            let head_end = at
                .checked_add(0x10)
                .ok_or_else(|| limit(origin, at as u64, "YSSD block header"))?;
            if head_end > buf.len() {
                return Err(truncated(origin, head_end, buf.len(), "YSSD block header"));
            }
            let dno = u32_at(buf, at);
            let slot = usize::try_from(dno)
                .ok()
                .and_then(|d| d.checked_sub(1))
                .filter(|&d| d < capacity)
                .ok_or_else(|| {
                    Diag::fatal(code::COUNT, Boundary::Format)
                        .at_data(origin, at as u64)
                        .with_detail(format!(
                            "YSSD block {i} has DNO={dno} outside 1..={capacity}"
                        ))
                })?;
            if index.contains_key(&dno) {
                return Err(Diag::fatal(code::COUNT, Boundary::Format)
                    .at_data(origin, at as u64)
                    .with_detail(format!("YSSD block {i}: duplicate DNO={dno}")));
            }

            let table_off = u32_at(buf, 0x10 + slot * 4) as usize;
            if table_off != at {
                return Err(Diag::fatal(code::COUNT, Boundary::Format)
                    .at_data(origin, (0x10 + slot * 4) as u64)
                    .with_detail(format!(
                        "YSSD block number disagrees with the offset table: DNO={dno} table entry={table_off:#x}, actual block offset={at:#x}"
                    )));
            }
            let clen = u32_at(buf, at + 8) as usize;
            let payload_at = at + 0x10;
            let end = payload_at
                .checked_add(clen)
                .ok_or_else(|| limit(origin, payload_at as u64, "YSSD block payload"))?;
            if end > buf.len() {
                return Err(truncated(origin, end, buf.len(), "YSSD block payload"));
            }
            index.insert(dno, entries.len() as u16);
            entries.push(YssdEntry {
                dno,
                btype: buf[at + 4],
                strict: buf[at + 5],
                var_id: u16_at(buf, at + 6),
                ulen: u32_at(buf, at + 12),
                compressed: buf[payload_at..end].to_vec(),
                raw: None,
            });
            at = end;
        }

        if buf[at..].iter().any(|&b| b != 0) {
            return Err(Diag::fatal(code::COUNT, Boundary::Format)
                .at_data(origin, at as u64)
                .with_detail(format!(
                    "{} non-zero trailing bytes after the YSSD block region (block count {block_count})",
                    buf.len() - at
                )));
        }
        Ok(Self {
            version: header.version,
            layout: YssdLayout::Modern,
            entries,
            index,
        })
    }

    fn parse_legacy(
        header: &crate::container::Header,
        buf: &[u8],
        origin: &[u8],
    ) -> Result<Self, Diag> {
        let count = header.word08 as usize;
        let mut entries = Vec::with_capacity(count);
        let mut index: std::collections::BTreeMap<u32, u16> = Default::default();
        let mut at = 0x10usize;
        let mut prev_dno = 0u32;
        for i in 0..count {
            let head_end = at
                .checked_add(8)
                .ok_or_else(|| limit(origin, at as u64, "YSSD legacy record header"))?;
            if head_end > buf.len() {
                return Err(truncated(
                    origin,
                    head_end,
                    buf.len(),
                    "YSSD legacy record header",
                ));
            }
            let dno = u32_at(buf, at);

            if dno == 0 || dno <= prev_dno {
                return Err(Diag::fatal(code::COUNT, Boundary::Format)
                    .at_data(origin, at as u64)
                    .with_detail(format!(
                        "YSSD legacy record {i}: id={dno} not ascending (previous {prev_dno})"
                    )));
            }
            prev_dno = dno;
            let btype = buf[at + 4];
            let strict = buf[at + 5];
            let var_id = u16_at(buf, at + 6);
            let payload_at = at + 8;

            let raw_end = match btype {
                0 => legacy_value_end(buf, payload_at, origin, dno)?,
                1 => legacy_image_end(buf, payload_at, origin, dno)?,
                other => {
                    return Err(Diag::fatal(code::LIMIT, Boundary::Format)
                        .at_data(origin, payload_at as u64)
                        .with_detail(format!(
                            "YSSD legacy record DNO={dno}: btype={other} payload length rule is not evidenced"
                        )));
                }
            };
            let raw = buf[payload_at..raw_end].to_vec();

            if btype == 0 {
                YssdValue::parse(&raw, origin, dno)?;
            }
            index.insert(dno, entries.len() as u16);
            entries.push(YssdEntry {
                dno,
                btype,
                strict,
                var_id,
                ulen: raw.len() as u32,
                compressed: Vec::new(),
                raw: Some(raw),
            });
            at = raw_end;
        }

        if buf[at..].iter().any(|&b| b != 0) {
            return Err(Diag::fatal(code::COUNT, Boundary::Format)
                .at_data(origin, at as u64)
                .with_detail(format!(
                    "{} non-zero trailing bytes after the YSSD legacy record region (record count {count})",
                    buf.len() - at
                )));
        }
        Ok(Self {
            version: header.version,
            layout: YssdLayout::Legacy,
            entries,
            index,
        })
    }

    #[must_use]
    pub fn entry(&self, dno: u32) -> Option<&YssdEntry> {
        self.index
            .get(&dno)
            .copied()
            .and_then(|i| self.entries.get(usize::from(i)))
    }
}

fn legacy_value_end(buf: &[u8], at: usize, origin: &[u8], dno: u32) -> Result<usize, Diag> {
    if at + 8 > buf.len() {
        return Err(truncated(
            origin,
            at + 8,
            buf.len(),
            "YSSD legacy value header",
        ));
    }
    let ty = u32_at(buf, at);
    if !matches!(ty, 1..=3) {
        return Err(Diag::fatal(code::COUNT, Boundary::Format)
            .at_data(origin, at as u64)
            .with_detail(format!(
                "YSSD legacy record DNO={dno}: value type {ty} outside 1..=3"
            )));
    }
    let dim = u32_at(buf, at + 4) as usize;
    if dim > 8 {
        return Err(Diag::fatal(code::LIMIT, Boundary::Format)
            .at_data(origin, (at + 4) as u64)
            .with_detail(format!(
                "YSSD legacy record DNO={dno}: dimensions {dim} > 8"
            )));
    }
    let head = at + 8 + dim * 4 + 4;
    if head > buf.len() {
        return Err(truncated(
            origin,
            head,
            buf.len(),
            "YSSD legacy value boundary",
        ));
    }
    let dlen = u32_at(buf, at + 8 + dim * 4) as usize;
    let end = head
        .checked_add(dlen)
        .ok_or_else(|| limit(origin, head as u64, "YSSD legacy value payload"))?;
    if end > buf.len() {
        return Err(truncated(
            origin,
            end,
            buf.len(),
            "YSSD legacy value payload",
        ));
    }
    Ok(end)
}

pub fn zlib_decompress(
    src: &[u8],
    expected_len: u32,
    origin: &[u8],
    dno: u32,
) -> Result<Vec<u8>, Diag> {
    let mut out = Vec::with_capacity(expected_len as usize);
    let mut decoder = flate2::read::ZlibDecoder::new(src);
    decoder
        .read_to_end(&mut out)
        .map_err(|e| codec_diag(origin, dno, format!("zlib decompress failed: {e}")))?;
    if out.len() as u64 != u64::from(expected_len) {
        return Err(codec_diag(
            origin,
            dno,
            format!(
                "zlib decompress length mismatch: header says {}, got {}",
                expected_len,
                out.len()
            ),
        ));
    }
    Ok(out)
}

#[must_use]
pub fn zlib_compress_level1(raw: &[u8]) -> Vec<u8> {
    zlib_compress(raw, 1)
}

#[must_use]
pub fn zlib_compress_level9(raw: &[u8]) -> Vec<u8> {
    zlib_compress(raw, 9)
}

fn zlib_compress(raw: &[u8], level: u32) -> Vec<u8> {
    let mut encoder = flate2::write::ZlibEncoder::new(
        Vec::with_capacity(raw.len() / 2 + 64),
        flate2::Compression::new(level),
    );

    let _ = encoder.write_all(raw);
    encoder
        .finish()
        .expect("ZlibEncoder finish over Vec never fails")
}

fn codec_diag(origin: &[u8], dno: u32, detail: String) -> Diag {
    Diag::fatal(code::YSSD_CODEC, Boundary::Format)
        .at_data(origin, 0)
        .with_detail(format!("DNO={dno}: {detail}"))
}

fn limit(origin: &[u8], at: u64, what: &str) -> Diag {
    Diag::fatal(code::LIMIT, Boundary::Format)
        .at_data(origin, at)
        .with_detail(format!("{what} exceeds the representable range"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YssdValue {
    pub ty: YssdValueType,

    pub dims: Vec<u32>,

    pub data: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YssdValueType {
    Int,
    Flt,
    Str,
}

impl YssdValueType {
    pub const fn code(self) -> u32 {
        match self {
            YssdValueType::Int => 1,
            YssdValueType::Flt => 2,
            YssdValueType::Str => 3,
        }
    }

    fn parse(code: u32) -> Option<Self> {
        match code {
            1 => Some(YssdValueType::Int),
            2 => Some(YssdValueType::Flt),
            3 => Some(YssdValueType::Str),
            _ => None,
        }
    }
}

impl YssdValue {
    #[must_use]
    pub fn element_count(&self) -> u64 {
        self.dims
            .iter()
            .map(|&d| u64::from(d))
            .product::<u64>()
            .max(if self.dims.is_empty() { 1 } else { 0 })
    }

    pub fn parse(raw: &[u8], origin: &[u8], dno: u32) -> Result<Self, Diag> {
        if raw.len() < 8 {
            return Err(truncated(origin, 8, raw.len(), "YSSD value payload header"));
        }
        let Some(ty) = YssdValueType::parse(u32_at(raw, 0)) else {
            return Err(Diag::fatal(code::COUNT, Boundary::Format)
                .at_data(origin, 0)
                .with_detail(format!(
                    "DNO={dno}: value type {} outside 1(INT)/2(FLT)/3(STR)",
                    u32_at(raw, 0)
                )));
        };
        let dim = u32_at(raw, 4) as usize;
        if dim > 8 {
            return Err(Diag::fatal(code::LIMIT, Boundary::Format)
                .at_data(origin, 4)
                .with_detail(format!(
                    "DNO={dno}: dimensions {dim} > 8 (engine caps the family at 900000)"
                )));
        }
        let dims_at = 8;
        let dlen_at = dims_at + dim * 4;
        if raw.len() < dlen_at + 4 {
            return Err(truncated(
                origin,
                dlen_at + 4,
                raw.len(),
                "YSSD value payload boundary",
            ));
        }
        let dims: Vec<u32> = raw[dims_at..dlen_at]
            .chunks_exact(4)
            .map(u32_at_nocopy)
            .collect();
        let dlen = u32_at(raw, dlen_at) as usize;
        let data_at = dlen_at + 4;
        if dlen > raw.len().saturating_sub(data_at) {
            return Err(truncated(
                origin,
                data_at + dlen,
                raw.len(),
                "YSSD value payload data",
            ));
        }
        let data = raw[data_at..data_at + dlen].to_vec();

        let elements = match ty {
            YssdValueType::Int | YssdValueType::Flt => {
                let count = dims
                    .iter()
                    .map(|&d| u64::from(d))
                    .product::<u64>()
                    .max(if dims.is_empty() { 1 } else { 0 });
                count.saturating_mul(8)
            }
            YssdValueType::Str => {
                let count = dims
                    .iter()
                    .map(|&d| u64::from(d))
                    .product::<u64>()
                    .max(if dims.is_empty() { 1 } else { 0 });
                let mut consumed = 0u64;
                let mut cursor = 0usize;
                for i in 0..count {
                    if cursor + 4 > data.len() {
                        return Err(truncated(
                            origin,
                            data_at + cursor + 4,
                            data_at + data.len(),
                            &format!("DNO={dno}: STR element [{i}] length header"),
                        ));
                    }
                    let len = u32_at(&data[cursor..], 0) as u64;
                    cursor += 4;
                    if cursor + len as usize > data.len() {
                        return Err(truncated(
                            origin,
                            data_at + cursor + len as usize,
                            data_at + data.len(),
                            &format!("DNO={dno}: STR element [{i}] content"),
                        ));
                    }
                    cursor += len as usize;
                    consumed = cursor as u64;
                }
                consumed
            }
        };
        if dlen as u64 != elements {
            return Err(Diag::fatal(code::COUNT, Boundary::Format)
                .at_data(origin, dlen_at as u64)
                .with_detail(format!(
                    "DNO={dno}: data length {dlen} disagrees with type/dimensions (expected {elements})"
                )));
        }
        Ok(Self { ty, dims, data })
    }

    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(12 + self.dims.len() * 4 + self.data.len());
        out.extend_from_slice(&self.ty.code().to_le_bytes());
        out.extend_from_slice(&(self.dims.len() as u32).to_le_bytes());
        for &d in &self.dims {
            out.extend_from_slice(&d.to_le_bytes());
        }
        out.extend_from_slice(&(self.data.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.data);
        out
    }
}

fn u32_at_nocopy(cell: &[u8]) -> u32 {
    u32::from_le_bytes([cell[0], cell[1], cell[2], cell[3]])
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlockCodec {
    #[default]
    Zlib,

    Snappy,
}

impl BlockCodec {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "zlib" => Ok(Self::Zlib),
            "snappy" => Ok(Self::Snappy),
            other => Err(format!(
                "save_codec accepts only zlib|snappy, got `{other}`"
            )),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Zlib => "zlib",
            Self::Snappy => "snappy",
        }
    }

    pub const fn default_container_version(self) -> u32 {
        match self {
            Self::Zlib => 0x1e0,
            Self::Snappy => 0x1e1,
        }
    }

    fn compress(self, raw: &[u8]) -> Vec<u8> {
        match self {
            Self::Zlib => zlib_compress_level1(raw),
            Self::Snappy => crate::snappy::compress(raw),
        }
    }

    #[must_use]
    pub fn detect(entry: &YssdEntry) -> Option<Self> {
        if entry.raw.is_some() || entry.dno == MEM_PACK_DNO || entry.btype > 1 {
            return None;
        }
        Some(if looks_like_zlib(&entry.compressed) {
            Self::Zlib
        } else {
            Self::Snappy
        })
    }
}

pub const MEM_PACK_DNO: u32 = 1024;

fn looks_like_zlib(src: &[u8]) -> bool {
    match src {
        [cmf, flg, ..] => cmf & 0x0f == 8 && (u32::from(*cmf) * 256 + u32::from(*flg)) % 31 == 0,
        _ => false,
    }
}

#[must_use]
pub fn encode_block_body(btype: u8, strict: u8, var_id: u16, raw_payload: &[u8]) -> Vec<u8> {
    encode_block_body_with(BlockCodec::Zlib, btype, strict, var_id, raw_payload)
}

#[must_use]
pub fn encode_block_body_with(
    codec: BlockCodec,
    btype: u8,
    strict: u8,
    var_id: u16,
    raw_payload: &[u8],
) -> Vec<u8> {
    let compressed = codec.compress(raw_payload);
    assemble_block_body(btype, strict, var_id, raw_payload.len(), &compressed)
}

#[must_use]
pub fn encode_block_body_zlib9(btype: u8, strict: u8, var_id: u16, raw_payload: &[u8]) -> Vec<u8> {
    let compressed = zlib_compress_level9(raw_payload);
    assemble_block_body(btype, strict, var_id, raw_payload.len(), &compressed)
}

fn assemble_block_body(
    btype: u8,
    strict: u8,
    var_id: u16,
    raw_len: usize,
    compressed: &[u8],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(12 + compressed.len());
    out.push(btype);
    out.push(strict);
    out.extend_from_slice(&var_id.to_le_bytes());
    out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
    out.extend_from_slice(&(raw_len as u32).to_le_bytes());
    out.extend_from_slice(compressed);
    out
}

#[derive(Debug)]
pub struct YssdWriter {
    blocks: Vec<(u32, Vec<u8>)>,
    version: u32,
}

impl YssdWriter {
    #[must_use]
    pub fn new(version: u32) -> Self {
        Self {
            blocks: Vec::new(),
            version,
        }
    }

    pub fn set_block(&mut self, dno: u32, body: Vec<u8>) {
        debug_assert!(
            (1..=1024).contains(&dno),
            "DNO out of range (manual file/save.html: 1~1024)"
        );
        self.blocks.push((dno, body));
    }

    #[must_use]
    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }

    #[must_use]
    pub fn build(self) -> Vec<u8> {
        let mut latest: std::collections::BTreeMap<u32, Vec<u8>> = Default::default();
        for (dno, body) in self.blocks {
            latest.insert(dno, body);
        }
        let mut out = Vec::with_capacity(DEFAULT_TABLE_END + latest.len() * 64);
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&self.version.to_le_bytes());
        out.extend_from_slice(&(latest.len() as u32).to_le_bytes());
        out.extend_from_slice(&DEFAULT_OFFSET_TABLE_LEN.to_le_bytes());
        let table_at = out.len();
        out.resize(table_at + DEFAULT_OFFSET_TABLE_LEN as usize * 4, 0);
        for (dno, body) in latest {
            let off = out.len() as u32;
            out.extend_from_slice(&dno.to_le_bytes());
            out.extend_from_slice(&body);
            let cell = table_at + (dno as usize - 1) * 4;
            out[cell..cell + 4].copy_from_slice(&off.to_le_bytes());
        }
        out
    }
}

#[derive(Debug)]
pub struct YssdLegacyWriter {
    version: u32,
    blocks: std::collections::BTreeMap<u32, (u8, u8, u16, Vec<u8>)>,
}

impl YssdLegacyWriter {
    #[must_use]
    pub fn new(version: u32) -> Self {
        Self {
            version,
            blocks: Default::default(),
        }
    }

    pub fn set_block(&mut self, dno: u32, btype: u8, strict: u8, var_id: u16, raw: Vec<u8>) {
        self.blocks.insert(dno, (btype, strict, var_id, raw));
    }

    #[must_use]
    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }

    #[must_use]
    pub fn build(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(0x10 + self.blocks.len() * 16);
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&self.version.to_le_bytes());
        out.extend_from_slice(&(self.blocks.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        for (dno, (btype, strict, var_id, raw)) in self.blocks {
            out.extend_from_slice(&dno.to_le_bytes());
            out.push(btype);
            out.push(strict);
            out.extend_from_slice(&var_id.to_le_bytes());
            out.extend_from_slice(&raw);
        }
        out
    }
}

fn legacy_image_end(buf: &[u8], at: usize, origin: &[u8], dno: u32) -> Result<usize, Diag> {
    if at + 8 > buf.len() {
        return Err(truncated(
            origin,
            at + 8,
            buf.len(),
            "YSSD legacy image header",
        ));
    }
    let a_len = u32_at(buf, at) as usize;
    let b_len = u32_at(buf, at + 4) as usize;
    if a_len == 0 || a_len > 0x1_0000 {
        return Err(Diag::fatal(code::LIMIT, Boundary::Format)
            .at_data(origin, at as u64)
            .with_detail(format!(
                "YSSD legacy record DNO={dno}: image A segment length {a_len} outside 1..=0x10000"
            )));
    }
    if b_len == 0 {
        return Err(Diag::fatal(code::LIMIT, Boundary::Format)
            .at_data(origin, (at + 4) as u64)
            .with_detail(format!(
                "YSSD legacy record DNO={dno}: image B segment length is 0"
            )));
    }
    let end = at
        .checked_add(8)
        .and_then(|n| n.checked_add(a_len))
        .and_then(|n| n.checked_add(b_len))
        .ok_or_else(|| limit(origin, at as u64, "YSSD legacy image payload"))?;
    if end > buf.len() {
        return Err(truncated(
            origin,
            end,
            buf.len(),
            "YSSD legacy image payload",
        ));
    }
    Ok(end)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YssdConfigPayload {
    pub section_a: Vec<u8>,
    pub section_b: Vec<u8>,
}

impl YssdConfigPayload {
    pub fn parse(raw: &[u8], origin: &[u8], dno: u32) -> Result<Self, Diag> {
        if raw.len() < 8 {
            return Err(truncated(
                origin,
                8,
                raw.len(),
                &format!("DNO={dno} config payload header"),
            ));
        }
        let (a_len, b_len) = (u32_at(raw, 0) as usize, u32_at(raw, 4) as usize);
        if a_len.saturating_add(b_len) > raw.len().saturating_sub(8) {
            return Err(truncated(
                origin,
                8 + a_len + b_len,
                raw.len(),
                &format!("DNO={dno} config payload segments (header says A={a_len} B={b_len})"),
            ));
        }
        Ok(Self {
            section_a: raw[8..8 + a_len].to_vec(),
            section_b: raw[8 + a_len..8 + a_len + b_len].to_vec(),
        })
    }

    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + self.section_a.len() + self.section_b.len());
        out.extend_from_slice(&(self.section_a.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.section_b.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.section_a);
        out.extend_from_slice(&self.section_b);
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YssdSubBlock {
    pub pad: u16,
    pub var_id: u16,
    pub ulen: u32,
    pub compressed: Vec<u8>,
}

impl YssdSubBlock {
    pub fn decompress(&self, origin: &[u8], dno: u32) -> Result<Vec<u8>, Diag> {
        decompress_payload(&self.compressed, self.ulen, origin, dno)
    }
}

fn decompress_payload(
    src: &[u8],
    expected_len: u32,
    origin: &[u8],
    dno: u32,
) -> Result<Vec<u8>, Diag> {
    match zlib_decompress(src, expected_len, origin, dno) {
        Ok(raw) => Ok(raw),
        Err(zlib_err) => match crate::snappy::decompress(src, expected_len) {
            Ok(raw) => Ok(raw),
            Err(snappy_err) => Err(codec_diag(
                origin,
                dno,
                format!(
                    "the compression layer is neither zlib nor snappy (zlib: {}; snappy: {snappy_err})",
                    zlib_err.detail
                ),
            )),
        },
    }
}

pub fn parse_multi_payload(raw: &[u8], origin: &[u8], dno: u32) -> Result<Vec<YssdSubBlock>, Diag> {
    let mut subs = Vec::new();
    let mut cursor = 0usize;
    while cursor < raw.len() {
        if cursor + 12 > raw.len() {
            return Err(truncated(
                origin,
                cursor + 12,
                raw.len(),
                &format!("DNO={dno} multi-variable sub-block header"),
            ));
        }
        let pad = u16_at(raw, cursor);
        let var_id = u16_at(raw, cursor + 2);
        let clen = u32_at(raw, cursor + 4) as usize;
        let ulen = u32_at(raw, cursor + 8);
        cursor += 12;
        if clen > raw.len().saturating_sub(cursor) {
            return Err(truncated(
                origin,
                cursor + clen,
                raw.len(),
                "YSSD multi-variable sub-block payload",
            ));
        }
        subs.push(YssdSubBlock {
            pad,
            var_id,
            ulen,
            compressed: raw[cursor..cursor + clen].to_vec(),
        });
        cursor += clen;
    }
    Ok(subs)
}

pub fn encode_multi_body(subs: &[YssdSubBlockRaw<'_>]) -> Vec<u8> {
    encode_multi_body_with(BlockCodec::Zlib, subs)
}

#[must_use]
pub fn encode_multi_body_with(codec: BlockCodec, subs: &[YssdSubBlockRaw<'_>]) -> Vec<u8> {
    let mut inner = Vec::new();
    let mut ulen_total: u64 = 0;
    for sub in subs {
        let compressed = codec.compress(sub.raw);
        inner.extend_from_slice(&0x0100u16.to_le_bytes());
        inner.extend_from_slice(&sub.var_id.to_le_bytes());
        inner.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        inner.extend_from_slice(&(sub.raw.len() as u32).to_le_bytes());
        inner.extend_from_slice(&compressed);
        ulen_total += sub.raw.len() as u64 + 12;
    }
    let mut out = Vec::with_capacity(12 + inner.len());
    out.push(2);
    out.push(1);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(inner.len() as u32).to_le_bytes());
    out.extend_from_slice(&(ulen_total as u32).to_le_bytes());
    out.extend_from_slice(&inner);
    out
}

#[derive(Clone, Copy, Debug)]
pub struct YssdSubBlockRaw<'a> {
    pub var_id: u16,
    pub raw: &'a [u8],
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_codec_parses_host_value() {
        assert_eq!(BlockCodec::parse("zlib"), Ok(BlockCodec::Zlib));
        assert_eq!(BlockCodec::parse(" Snappy "), Ok(BlockCodec::Snappy));
        let error = BlockCodec::parse("lz4").unwrap_err();
        assert!(
            error.contains("zlib|snappy"),
            "the message must list all accepted values: {error}"
        );

        for codec in [BlockCodec::Zlib, BlockCodec::Snappy] {
            assert_eq!(BlockCodec::parse(codec.as_str()), Ok(codec));
        }
    }

    #[test]
    fn scalar_int_payload_compresses_to_pinned_zlib_level1() {
        let payload = YssdValue {
            ty: YssdValueType::Int,
            dims: Vec::new(),
            data: 5i64.to_le_bytes().to_vec(),
        };
        let compressed = zlib_compress_level1(&payload.to_bytes());

        assert_eq!(
            compressed,
            [
                0x78, 0x01, 0x63, 0x64, 0x80, 0x00, 0x0e, 0x20, 0xc5, 0x0a, 0x65, 0x03, 0x00, 0x00,
                0xb0, 0x00, 0x0f,
            ]
        );
        let back = YssdValue::parse(
            &zlib_decompress(&compressed, payload.to_bytes().len() as u32, b"t", 1).expect("zlib"),
            b"t",
            1,
        )
        .expect("parse");
        assert_eq!(back, payload);
    }

    #[test]
    fn writer_roundtrips_a_synthetic_container() {
        let payload = YssdValue {
            ty: YssdValueType::Int,
            dims: vec![3],
            data: vec![0u8; 24],
        };
        let mut writer = YssdWriter::new(0x1234);
        writer.set_block(2, encode_block_body(0, 1, 0x0a43, &payload.to_bytes()));
        writer.set_block(1, encode_block_body(0, 1, 0x0a44, &payload.to_bytes()));
        let bytes = writer.build();
        let save = YssdSave::parse(&bytes, b"synthetic").expect("parse");
        assert_eq!(save.version, 0x1234);
        assert_eq!(save.entries.len(), 2);

        assert_eq!(save.entries[0].dno, 1);
        assert_eq!(save.entries[1].dno, 2);
        assert_eq!(save.entry(2).expect("dno2").var_id, 0x0a43);

        let mut again = YssdWriter::new(0x1234);
        for entry in &save.entries {
            let raw = entry.decompress(b"synthetic").expect("decompress");
            again.set_block(
                entry.dno,
                encode_block_body(entry.btype, entry.strict, entry.var_id, &raw),
            );
        }
        assert_eq!(again.build(), bytes);
    }

    #[test]
    fn value_payload_rejects_bad_shapes() {
        let mut raw = Vec::new();
        raw.extend_from_slice(&1u32.to_le_bytes());
        raw.extend_from_slice(&1u32.to_le_bytes());
        raw.extend_from_slice(&2u32.to_le_bytes());
        raw.extend_from_slice(&8u32.to_le_bytes());
        raw.extend_from_slice(&0i64.to_le_bytes());
        let err = YssdValue::parse(&raw, b"t", 7).expect_err("count mismatch");
        assert_eq!(err.code, code::COUNT);

        let mut bad = Vec::new();
        bad.extend_from_slice(&9u32.to_le_bytes());
        bad.extend_from_slice(&0u32.to_le_bytes());
        bad.extend_from_slice(&0u32.to_le_bytes());
        assert_eq!(
            YssdValue::parse(&bad, b"t", 7).expect_err("type").code,
            code::COUNT
        );
    }

    #[test]
    fn parse_accepts_any_version_but_checks_structure() {
        let mut bad_magic = vec![b'X', b'S', b'S', b'D'];
        bad_magic.extend_from_slice(&0x1234u32.to_le_bytes());
        bad_magic.extend_from_slice(&[0u8; 8]);
        bad_magic.resize(DEFAULT_TABLE_END, 0);
        assert_eq!(
            YssdSave::parse(&bad_magic, b"t").expect_err("magic").code,
            code::MAGIC
        );

        for version in [0x138u32, 0x1e0, 0x1e1, 0x1ef] {
            let mut bytes = Vec::new();
            bytes.extend_from_slice(b"YSSD");
            bytes.extend_from_slice(&version.to_le_bytes());
            bytes.extend_from_slice(&0u32.to_le_bytes());

            bytes.extend_from_slice(&DEFAULT_OFFSET_TABLE_LEN.to_le_bytes());
            bytes.resize(DEFAULT_TABLE_END, 0);
            let save = YssdSave::parse(&bytes, b"t").expect("a valid structure is accepted");
            assert_eq!(save.version, version);
            assert!(save.entries.is_empty());
        }

        let mut zero = Vec::new();
        zero.extend_from_slice(b"YSSD");
        zero.extend_from_slice(&0x1234u32.to_le_bytes());
        zero.extend_from_slice(&0u32.to_le_bytes());
        zero.extend_from_slice(&0u32.to_le_bytes());
        let empty = YssdSave::parse(&zero, b"t").expect("empty legacy container");
        assert_eq!(empty.layout, YssdLayout::Legacy);
        assert!(empty.entries.is_empty());

        let mut zero_with_count = zero.clone();
        zero_with_count[8..12].copy_from_slice(&1u32.to_le_bytes());
        assert_eq!(
            YssdSave::parse(&zero_with_count, b"t")
                .expect_err("truncated legacy")
                .code,
            code::TRUNCATED
        );
    }

    #[test]
    fn parse_uses_header_capacity_not_a_constant() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"YSSD");
        bytes.extend_from_slice(&0x1e1u32.to_le_bytes());
        bytes.extend_from_slice(&1u32.to_le_bytes());

        bytes.extend_from_slice(&4u32.to_le_bytes());

        let table_at = bytes.len();
        bytes.resize(table_at + 4 * 4, 0);
        let block_at = bytes.len() as u32;
        bytes[table_at + 4..table_at + 8].copy_from_slice(&block_at.to_le_bytes());
        bytes.extend_from_slice(&2u32.to_le_bytes());

        bytes.push(0);

        bytes.push(1);

        bytes.extend_from_slice(&0x1234u16.to_le_bytes());

        bytes.extend_from_slice(&0u32.to_le_bytes());

        bytes.extend_from_slice(&0u32.to_le_bytes());

        let save = YssdSave::parse(&bytes, b"t").expect("parse");
        assert_eq!(save.entry(2).expect("dno2").var_id, 0x1234);
        assert!(save.entry(1).is_none());
        assert!(save.entry(5).is_none(), "past the table capacity = None");
    }

    #[test]
    fn unused_offset_slots_may_contain_garbage() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"YSSD");
        bytes.extend_from_slice(&0x138u32.to_le_bytes());
        bytes.extend_from_slice(&1u32.to_le_bytes());

        bytes.extend_from_slice(&4u32.to_le_bytes());

        let table_at = bytes.len();
        bytes.resize(table_at + 4 * 4, 0);
        let block_at = bytes.len() as u32;
        bytes[table_at..table_at + 4].copy_from_slice(&block_at.to_le_bytes());
        for slot in 1..4 {
            bytes[table_at + slot * 4..table_at + slot * 4 + 4]
                .copy_from_slice(&0xdead_beefu32.to_le_bytes());
        }
        bytes.extend_from_slice(&1u32.to_le_bytes());

        bytes.push(0);

        bytes.push(1);

        bytes.extend_from_slice(&0x0a44u16.to_le_bytes());

        bytes.extend_from_slice(&0u32.to_le_bytes());

        bytes.extend_from_slice(&0u32.to_le_bytes());

        let save = YssdSave::parse(&bytes, b"t").expect("garbage unused slots must be ignored");
        assert_eq!(save.entries.len(), 1);
        assert_eq!(save.entry(1).expect("dno1").var_id, 0x0a44);
        assert!(save.entry(2).is_none());
    }

    #[test]
    fn writer_preserves_requested_version() {
        let mut writer = YssdWriter::new(0x1e1);
        writer.set_block(1, encode_block_body(0, 1, 0x0a44, &[0u8; 8]));
        let bytes = writer.build();
        let save = YssdSave::parse(&bytes, b"t").expect("parse");
        assert_eq!(save.version, 0x1e1);
    }

    #[test]
    fn legacy_writer_roundtrips_and_parses_by_structure() {
        let first = YssdValue {
            ty: YssdValueType::Int,
            dims: vec![2],
            data: vec![1u8; 16],
        };
        let second = YssdValue {
            ty: YssdValueType::Str,
            dims: Vec::new(),
            data: {
                let mut out = Vec::new();
                out.extend_from_slice(&3u32.to_le_bytes());
                out.extend_from_slice(b"abc");
                out
            },
        };
        let mut writer = YssdLegacyWriter::new(0x107);
        writer.set_block(2010, 0, 0, 0, second.to_bytes());
        writer.set_block(1, 0, 0, 0, first.to_bytes());
        let bytes = writer.build();

        assert_eq!(&bytes[..4], b"YSSD");
        assert_eq!(u32_at(&bytes, 4), 0x107);
        assert_eq!(u32_at(&bytes, 8), 2);
        assert_eq!(u32_at(&bytes, 0x0c), 0);
        let save = YssdSave::parse(&bytes, b"t").expect("parse legacy");
        assert_eq!(save.layout, YssdLayout::Legacy);
        assert_eq!(
            save.entries.iter().map(|e| e.dno).collect::<Vec<_>>(),
            vec![1, 2010],
            "records are ascending by id"
        );
        assert_eq!(
            save.entry(2010)
                .expect("dno 2010")
                .decompress(b"t")
                .unwrap(),
            second.to_bytes()
        );

        let mut again = YssdLegacyWriter::new(save.version);
        for entry in &save.entries {
            again.set_block(
                entry.dno,
                entry.btype,
                entry.strict,
                entry.var_id,
                entry.decompress(b"t").unwrap(),
            );
        }
        assert_eq!(again.build(), bytes);

        let mut bad = bytes.clone();
        let mut at = 0x10 + 8 + first.to_bytes().len();

        bad[at..at + 4].copy_from_slice(&1u32.to_le_bytes());
        assert!(YssdSave::parse(&bad, b"t").is_err());
    }

    #[test]
    fn legacy_record_with_unknown_btype_is_rejected() {
        let payload = YssdValue {
            ty: YssdValueType::Int,
            dims: Vec::new(),
            data: 7i64.to_le_bytes().to_vec(),
        };
        let mut writer = YssdLegacyWriter::new(0x107);
        writer.set_block(1, 2, 0, 0, payload.to_bytes());
        let bytes = writer.build();
        let err = YssdSave::parse(&bytes, b"t").expect_err("btype 2 length unknown");
        assert!(err.detail.contains("btype=2"), "{}", err.detail);
    }

    #[test]
    fn legacy_image_record_is_length_closed() {
        let a = vec![0xaau8; 0x2b0];
        let b = vec![0xbbu8; 4 * 3 * 4];
        let mut raw = Vec::new();
        raw.extend_from_slice(&(a.len() as u32).to_le_bytes());
        raw.extend_from_slice(&(b.len() as u32).to_le_bytes());
        raw.extend_from_slice(&a);
        raw.extend_from_slice(&b);
        let mut writer = YssdLegacyWriter::new(0x107);
        let scalar = YssdValue {
            ty: YssdValueType::Int,
            dims: Vec::new(),
            data: 5i64.to_le_bytes().to_vec(),
        };
        writer.set_block(1, 0, 0, 0, scalar.to_bytes());
        writer.set_block(2, 1, 0, 0, raw.clone());
        let bytes = writer.build();
        let save = YssdSave::parse(&bytes, b"t").expect("legacy image record");
        assert_eq!(save.entries.len(), 2);
        assert_eq!(save.entry(2).expect("dno2").btype, 1);
        assert_eq!(save.entry(2).expect("dno2").decompress(b"t").unwrap(), raw);
    }
}
