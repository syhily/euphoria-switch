mod yssd_save;
pub use yssd_save::YssdSave;

use super::*;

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

pub(super) fn legacy_value_end(
    buf: &[u8],
    at: usize,
    origin: &[u8],
    dno: u32,
) -> Result<usize, Diag> {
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

pub(super) fn legacy_image_end(
    buf: &[u8],
    at: usize,
    origin: &[u8],
    dno: u32,
) -> Result<usize, Diag> {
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

pub(super) fn decompress_payload(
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

#[derive(Clone, Copy, Debug)]
pub struct YssdSubBlockRaw<'a> {
    pub var_id: u16,
    pub raw: &'a [u8],
}
