mod reader;
pub use reader::{
    encode_multi_body, parse_multi_payload, zlib_decompress, YssdEntry, YssdSave, YssdSubBlock,
    YssdSubBlockRaw,
};
mod codec;
use codec::{assemble_block_body, codec_diag, limit, zlib_compress};
pub use codec::{BlockCodec, MEM_PACK_DNO};
mod value;
pub use value::{YssdValue, YssdValueType};
mod writer;
pub use writer::{YssdConfigPayload, YssdLegacyWriter, YssdWriter};

use std::io::{Read, Write};

use crate::code;
use crate::container::{read_header, truncated, u16_at, u32_at};
use yu_diag::{Boundary, Diag};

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
