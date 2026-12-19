mod codec;
mod reader;
mod value;
mod writer;

use std::io::Read;
use std::io::Write;

pub use codec::BlockCodec;
pub use codec::MEM_PACK_DNO;
use codec::assemble_block_body;
use codec::codec_diag;
use codec::limit;
use codec::zlib_compress;
pub use reader::YssdEntry;
pub use reader::YssdSave;
pub use reader::YssdSubBlock;
pub use reader::YssdSubBlockRaw;
pub use reader::encode_multi_body;
pub use reader::parse_multi_payload;
pub use reader::zlib_decompress;
pub use value::YssdValue;
pub use value::YssdValueType;
pub use writer::YssdConfigPayload;
pub use writer::YssdLegacyWriter;
pub use writer::YssdWriter;
use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::container::read_header;
use crate::container::truncated;
use crate::container::u16_at;
use crate::container::u32_at;

pub const MAGIC: [u8; 4] = *b"YSSD";

pub const DEFAULT_OFFSET_TABLE_LEN: u32 = 0x400;

pub const DEFAULT_TABLE_END: usize = 0x10 + DEFAULT_OFFSET_TABLE_LEN as usize * 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YssdLayout {
    Modern,
    Legacy,
}

#[must_use]
pub fn zlib_compress_level1(raw: &[u8]) -> Vec<u8> {
    zlib_compress(raw, 1)
}

#[must_use]
pub fn zlib_compress_level9(raw: &[u8]) -> Vec<u8> {
    zlib_compress(raw, 9)
}

#[must_use]
pub fn encode_block_body(btype: u8, strict: u8, var_id: u16, raw_payload: &[u8]) -> Vec<u8> {
    encode_block_body_with(BlockCodec::Zlib, btype, strict, var_id, raw_payload)
}

#[must_use]
pub fn encode_block_body_with(codec: BlockCodec, btype: u8, strict: u8, var_id: u16, raw_payload: &[u8]) -> Vec<u8> {
    let compressed = codec.compress(raw_payload);
    assemble_block_body(btype, strict, var_id, raw_payload.len(), &compressed)
}

#[must_use]
pub fn encode_block_body_zlib9(btype: u8, strict: u8, var_id: u16, raw_payload: &[u8]) -> Vec<u8> {
    let compressed = zlib_compress_level9(raw_payload);
    assemble_block_body(btype, strict, var_id, raw_payload.len(), &compressed)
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
