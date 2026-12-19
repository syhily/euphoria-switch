mod candidate;
mod header;
mod layout;
mod profile;
pub use layout::ENTRY_META_LEN;
pub use layout::ENTRY_STEP_EXTRA;
pub use layout::LEGACY_ENTRY_META_LEN;
pub use layout::LEGACY_ENTRY_STEP_EXTRA;
pub use layout::LEGACY_REPACK_TAIL_PER_ENTRY;
pub use layout::MAX_ENTRY_COUNT;
pub use layout::MAX_INDEX_BYTES;
mod name;
pub use name::NAME_LEN_TABLE_00;
pub use name::NAME_LEN_TABLE_04;
pub use name::NAME_LEN_TABLE_10;
use name::NAME_LEN_TABLE_V500;
mod build;
use build::build_crc32_table;
use build::build_table;
pub use name::name_len_code;
pub use name::name_len_from_code;
pub use name::name_len_table;
mod murmur2;
pub use murmur2::murmur2;
pub use murmur2::murmur2_xor;
mod crc32;
pub use crc32::crc32;
use crc32::crc32_xor;
mod adler32;
pub use adler32::adler32;
use adler32::adler32_xor;
mod xxh32;
pub use xxh32::xxh32;
use xxh32::xxh32_xor;
mod ypf_source;
pub use ypf_source::YpfSource;
mod select;
use select::select_layout;
mod parse;
pub use parse::parse_index;
mod zlib;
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

pub use candidate::Candidate;
use candidate::LayoutOutcome;
pub use candidate::RawEntry;
pub use candidate::decompress_payload;
use candidate::detect_name_key;
use candidate::dialect_for;
use candidate::find_embedded_ypf;
use candidate::io_error;
pub use candidate::looks_like_zlib_header;
use candidate::path_bytes;
use candidate::summarize_failures;
use candidate::wz_unscramble;
use flate2::Decompress;
use flate2::FlushDecompress;
use flate2::Status;
pub use header::ChecksumPolicy;
pub use header::YpfEntryInfo;
pub use header::YpfHeader;
pub use header::YpfParseStats;
use layout::MAX_INFLATE_BYTES;
pub use profile::EntryWidth;
pub use profile::HashAlg;
pub use profile::IndexSizeMode;
pub use profile::LenMap;
pub use profile::YpfDialect;
pub use profile::YpfProfile;
pub use profile::candidate_profiles;
use profile::index_len_for;
use yu_diag::Boundary;
use yu_diag::Diag;
use yu_diag::code;
use zlib::zlib_header_raw_payload;
use zlib::zlib_payload;
pub use zlib::zlib_prefix;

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
