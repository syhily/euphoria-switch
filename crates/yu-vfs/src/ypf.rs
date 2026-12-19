mod build;
mod candidate;
mod hash;
mod header;
mod layout;
mod name;
mod open;
mod parse;
mod payload;
mod profile;
mod select;
mod source;

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::io::Seek;
use std::io::SeekFrom;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use build::build_crc32_table;
use build::build_table;
pub use candidate::Candidate;
use candidate::LayoutOutcome;
pub use candidate::RawEntry;
use candidate::detect_name_key;
use candidate::dialect_for;
use candidate::find_embedded_ypf;
use candidate::io_error;
use candidate::path_bytes;
use candidate::summarize_failures;
use flate2::Decompress;
use flate2::FlushDecompress;
use flate2::Status;
pub use hash::adler32;
use hash::adler32_xor;
pub use hash::crc32;
use hash::crc32_xor;
pub use hash::murmur2;
pub use hash::murmur2_xor;
pub use hash::xxh32;
use hash::xxh32_xor;
pub use header::ChecksumPolicy;
pub use header::YpfEntryInfo;
pub use header::YpfHeader;
pub use header::YpfParseStats;
pub use layout::ENTRY_META_LEN;
pub use layout::ENTRY_STEP_EXTRA;
pub use layout::LEGACY_ENTRY_META_LEN;
pub use layout::LEGACY_ENTRY_STEP_EXTRA;
pub use layout::LEGACY_REPACK_TAIL_PER_ENTRY;
pub use layout::MAX_ENTRY_COUNT;
pub use layout::MAX_INDEX_BYTES;
use layout::MAX_INFLATE_BYTES;
pub use name::NAME_LEN_TABLE_00;
pub use name::NAME_LEN_TABLE_04;
pub use name::NAME_LEN_TABLE_10;
use name::NAME_LEN_TABLE_V500;
pub use name::name_len_code;
pub use name::name_len_from_code;
pub use name::name_len_table;
pub use parse::parse_index;
pub use payload::decompress_payload;
pub use payload::looks_like_zlib_header;
use payload::wz_unscramble;
pub use payload::zlib_prefix;
pub use profile::EntryWidth;
pub use profile::HashAlg;
pub use profile::IndexSizeMode;
pub use profile::LenMap;
pub use profile::YpfDialect;
pub use profile::YpfProfile;
pub use profile::candidate_profiles;
use profile::index_len_for;
use select::select_layout;
pub use source::YpfSource;
use yu_diag::Boundary;
use yu_diag::Diag;
use yu_diag::code;

use crate::Codec;
use crate::DataSource;
use crate::DirTree;
use crate::Entry;
use crate::LookupKey;
use crate::missing;

pub const YPF_MAGIC: [u8; 4] = *b"YPF\0";

pub const VERIFIED_MAX_VERSION: u32 = 495;

pub const HEADER_LEN: usize = 0x20;

pub const INDEX_START: usize = 0x20;

const CRC32_TABLE: [u32; 256] = build_crc32_table();

pub fn meta_len(_version: u32) -> usize {
    ENTRY_META_LEN
}
