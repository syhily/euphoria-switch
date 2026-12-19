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

pub use hash::adler32;
pub use hash::crc32;
pub use header::ChecksumPolicy;
pub use header::YpfEntryInfo;
pub use header::YpfHeader;
pub use header::YpfParseStats;
pub use name::NAME_LEN_TABLE;
pub use name::name_len_code;
pub use name::name_len_from_code;
pub use name::name_len_table;
pub use parse::parse_index;
pub use payload::decompress_payload;
pub use payload::looks_like_zlib_header;
pub use payload::zlib_prefix;
pub use profile::HashAlg;
pub use profile::YPF_PROFILE;
pub use profile::YpfProfile;
pub use source::YpfSource;

pub const YPF_MAGIC: [u8; 4] = *b"YPF\0";

pub const HEADER_LEN: usize = 0x20;

pub const INDEX_START: usize = 0x20;

pub const ENTRY_META_LEN: usize = 18;

pub const MAX_ENTRY_COUNT: usize = 99_999;

pub const MAX_INDEX_BYTES: usize = 256 * 1024 * 1024;

pub(crate) const MAX_INFLATE_BYTES: usize = 64 * 1024 * 1024;
