mod reader;
mod value;

use std::io::Write;

pub use reader::YssdEntry;
pub use reader::YssdSave;
pub use reader::zlib_decompress;
pub use value::YssdValue;
pub use value::YssdValueType;
use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;

pub const MAGIC: [u8; 4] = *b"YSSD";
pub const VERSION: u32 = 0x138;
pub const DEFAULT_OFFSET_TABLE_LEN: u32 = 0x400;
pub const DEFAULT_TABLE_END: usize = 0x10 + DEFAULT_OFFSET_TABLE_LEN as usize * 4;
pub fn zlib_compress_level1(raw: &[u8]) -> Vec<u8> {
    zlib_compress(raw, 1)
}
pub fn encode_block_body(btype: u8, strict: u8, var_id: u16, raw_payload: &[u8]) -> Vec<u8> {
    let compressed = zlib_compress_level1(raw_payload);
    assemble_block_body(btype, strict, var_id, raw_payload.len(), &compressed)
}
fn zlib_compress(raw: &[u8], level: u32) -> Vec<u8> {
    let mut encoder =
        flate2::write::ZlibEncoder::new(Vec::with_capacity(raw.len() / 2 + 64), flate2::Compression::new(level));

    let _ = encoder.write_all(raw);
    encoder.finish().unwrap_or_default()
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
fn assemble_block_body(btype: u8, strict: u8, var_id: u16, raw_len: usize, compressed: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(12 + compressed.len());
    out.push(btype);
    out.push(strict);
    out.extend_from_slice(&var_id.to_le_bytes());
    out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
    out.extend_from_slice(&(raw_len as u32).to_le_bytes());
    out.extend_from_slice(compressed);
    out
}
#[derive(Debug, Default)]
pub struct YssdWriter {
    blocks: Vec<(u32, Vec<u8>)>,
}
impl YssdWriter {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_block(&mut self, dno: u32, body: Vec<u8>) {
        debug_assert!((1..=1024).contains(&dno), "DNO out of range (1..=1024)");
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
        out.extend_from_slice(&VERSION.to_le_bytes());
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
