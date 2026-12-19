mod codec;
mod reader;
mod value;
mod writer;

use codec::assemble_block_body;
pub use reader::YssdEntry;
pub use reader::YssdSave;
pub use reader::zlib_decompress;
pub use value::YssdValue;
pub use value::YssdValueType;
pub use writer::YssdWriter;

pub const MAGIC: [u8; 4] = *b"YSSD";

pub const VERSION: u32 = 0x138;

pub const DEFAULT_OFFSET_TABLE_LEN: u32 = 0x400;

pub const DEFAULT_TABLE_END: usize = 0x10 + DEFAULT_OFFSET_TABLE_LEN as usize * 4;

pub fn zlib_compress_level1(raw: &[u8]) -> Vec<u8> {
    codec::zlib_compress(raw, 1)
}

pub fn encode_block_body(btype: u8, strict: u8, var_id: u16, raw_payload: &[u8]) -> Vec<u8> {
    let compressed = zlib_compress_level1(raw_payload);
    assemble_block_body(btype, strict, var_id, raw_payload.len(), &compressed)
}
