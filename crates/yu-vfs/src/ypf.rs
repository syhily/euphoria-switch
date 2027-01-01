mod candidate;
mod hash;
mod lookup;
mod open;
mod parse;
mod profile;
mod select;
mod source;

use flate2::Decompress;
use flate2::FlushDecompress;
use flate2::Status;
pub use hash::adler32;
pub use hash::crc32;
pub use parse::parse_index;
pub use profile::HashAlg;
pub use profile::YPF_PROFILE;
pub use profile::YpfProfile;
pub use source::YpfSource;
use yu_diag::Boundary;
use yu_diag::Diag;
use yu_diag::code;

use crate::LookupKey;
use crate::ypf::hash::build_table;

pub const YPF_MAGIC: [u8; 4] = *b"YPF\0";
pub const HEADER_LEN: usize = 0x20;
pub const INDEX_START: usize = 0x20;
pub const ENTRY_META_LEN: usize = 18;
pub const MAX_ENTRY_COUNT: usize = 99_999;
pub const MAX_INDEX_BYTES: usize = 256 * 1024 * 1024;
pub(crate) const MAX_INFLATE_BYTES: usize = 64 * 1024 * 1024;

pub(super) const NAME_LEN_SWAPS: [(u8, u8); 12] = [
    (3, 0x48),
    (6, 0x35),
    (9, 0x0b),
    (0x0c, 0x10),
    (0x0d, 0x13),
    (0x11, 0x19),
    (0x15, 0x1b),
    (0x1c, 0x1e),
    (0x20, 0x23),
    (0x26, 0x29),
    (0x2c, 0x2f),
    (0x2e, 0x32),
];

pub const NAME_LEN_TABLE: [u8; 256] = build_table(&NAME_LEN_SWAPS);

pub fn name_len_from_code(len_enc: u8) -> u8 {
    NAME_LEN_TABLE[0xffu8.wrapping_sub(len_enc) as usize]
}

pub fn name_len_code(name_len: u8) -> u8 {
    0xffu8.wrapping_sub(NAME_LEN_TABLE[name_len as usize])
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YpfHeader {
    pub version: u32,
    pub entry_count: u32,
    pub data_start: u32,
    pub reserved: [u8; 16],
    pub file_len: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YpfEntryInfo {
    pub name: Vec<u8>,
    pub normalized: LookupKey,
    pub name_hash: u32,
    pub name_hash_ok: bool,
    pub file_type: u8,
    pub compressed: bool,
    pub uncompressed_size: u32,
    pub compressed_size: u32,
    pub data_offset: u64,
    pub payload_hash: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YpfParseStats {
    pub declared_entries: u32,
    pub parsed_entries: usize,
    pub index_start: usize,
    pub index_bytes: usize,
    pub consumed_bytes: usize,
    pub closed: bool,
    pub name_hash_matches: usize,
    pub name_key: u8,
    pub meta_len: usize,
    pub type_counts: Vec<(u8, usize)>,
    pub compressed_entries: usize,
}

pub fn zlib_prefix(raw: &[u8], want: usize) -> Option<Vec<u8>> {
    let mut out = vec![0u8; want];
    let mut decoder = Decompress::new(true);
    decoder.decompress(raw, &mut out, FlushDecompress::Finish).ok()?;
    (decoder.total_out() as usize == want).then_some(out)
}

pub fn decompress_payload(raw: &[u8], expected: u32, origin: &[u8], offset: u64) -> Result<Vec<u8>, Diag> {
    let want = expected as usize;
    if want > MAX_INFLATE_BYTES {
        return Err(Diag::fatal(code::vfs::YPF_DECOMPRESS, Boundary::Data)
            .at_data(origin.to_vec(), offset)
            .with_detail(format!(
                "expected size {expected} exceeds the {MAX_INFLATE_BYTES}-byte cap"
            )));
    }
    let mut out = vec![0u8; want + 1];
    let mut decoder = Decompress::new(true);
    let result = decoder.decompress(raw, &mut out, FlushDecompress::Finish);
    match result {
        Ok(Status::StreamEnd)
            if (decoder.total_out() as usize) == want && (decoder.total_in() as usize) == raw.len() =>
        {
            out.truncate(want);
            Ok(out)
        }
        other => Err(Diag::fatal(code::vfs::YPF_DECOMPRESS, Boundary::Data)
            .at_data(origin.to_vec(), offset)
            .with_detail(format!(
                "zlib inflate failed: status={other:?}, produced={} expected={want}, consumed={} input={}",
                decoder.total_out(),
                decoder.total_in(),
                raw.len()
            ))),
    }
}
