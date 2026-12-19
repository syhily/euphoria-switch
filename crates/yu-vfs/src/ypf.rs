mod candidate;
mod hash;
mod header;
mod lookup;
mod name;
mod open;
mod parse;
mod payload;
mod profile;
mod select;
mod source;

pub use candidate::Candidate;
pub use candidate::RawEntry;
pub use hash::adler32;
use hash::build_crc32_table;
pub use hash::crc32;
pub use hash::murmur2;
pub use hash::murmur2_xor;
pub use hash::xxh32;
pub use header::ChecksumPolicy;
pub use header::YpfEntryInfo;
pub use header::YpfHeader;
pub use header::YpfParseStats;
pub use name::NAME_LEN_TABLE_00;
pub use name::NAME_LEN_TABLE_04;
pub use name::NAME_LEN_TABLE_10;
pub use name::name_len_code;
pub use name::name_len_from_code;
pub use name::name_len_table;
pub use parse::parse_index;
pub use payload::decompress_payload;
pub use payload::looks_like_zlib_header;
pub use payload::zlib_prefix;
pub use profile::EntryWidth;
pub use profile::HashAlg;
pub use profile::IndexSizeMode;
pub use profile::LenMap;
pub use profile::YpfDialect;
pub use profile::YpfProfile;
pub use profile::candidate_profiles;
pub use source::YpfSource;

pub const YPF_MAGIC: [u8; 4] = *b"YPF\0";

pub const VERIFIED_MAX_VERSION: u32 = 495;

pub const HEADER_LEN: usize = 0x20;

pub const INDEX_START: usize = 0x20;

pub const ENTRY_META_LEN: usize = 22;

pub const ENTRY_STEP_EXTRA: usize = 27;

pub const LEGACY_REPACK_TAIL_PER_ENTRY: usize = 4;

pub const LEGACY_ENTRY_META_LEN: usize = 18;

pub const LEGACY_ENTRY_STEP_EXTRA: usize = 23;

pub const MAX_ENTRY_COUNT: usize = 99_999;

pub const MAX_INDEX_BYTES: usize = 256 * 1024 * 1024;

pub(crate) const MAX_INFLATE_BYTES: usize = 64 * 1024 * 1024;

const CRC32_TABLE: [u32; 256] = build_crc32_table();

pub fn meta_len(_version: u32) -> usize {
    ENTRY_META_LEN
}
