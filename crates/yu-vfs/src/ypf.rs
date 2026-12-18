mod entry;
pub use entry::{ENTRY_META_LEN, ENTRY_STEP_EXTRA};
mod legacy;
pub use legacy::{LEGACY_ENTRY_META_LEN, LEGACY_ENTRY_STEP_EXTRA, LEGACY_REPACK_TAIL_PER_ENTRY};
mod max;
use max::MAX_INFLATE_BYTES;
pub use max::{MAX_ENTRY_COUNT, MAX_INDEX_BYTES};
mod name;
use name::NAME_LEN_TABLE_V500;
pub use name::{NAME_LEN_TABLE_00, NAME_LEN_TABLE_04, NAME_LEN_TABLE_10};
mod build;
use build::{build_crc32_table, build_table};
mod name_;
pub use name_::{name_len_code, name_len_from_code, name_len_table};
mod murmur2;
pub use murmur2::{murmur2, murmur2_xor};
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
pub use zlib::zlib_prefix;
use zlib::{zlib_header_raw_payload, zlib_payload};

use crate::{missing, Codec, DataSource, DirTree, Entry, LookupKey};
use flate2::{Decompress, FlushDecompress, Status};
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use yu_diag::{code, Boundary, Diag};

pub const YPF_MAGIC: [u8; 4] = *b"YPF\0";

pub const VERIFIED_MAX_VERSION: u32 = 495;

pub const HEADER_LEN: usize = 0x20;

pub const INDEX_START: usize = 0x20;

const CRC32_TABLE: [u32; 256] = build_crc32_table();

pub fn meta_len(_version: u32) -> usize {
    ENTRY_META_LEN
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HashAlg {
    Crc32,
    Adler32,
    Murmur2,
    Xxh32,
}

impl HashAlg {
    pub fn as_str(self) -> &'static str {
        match self {
            HashAlg::Crc32 => "crc32",
            HashAlg::Adler32 => "adler32",
            HashAlg::Murmur2 => "murmur2",
            HashAlg::Xxh32 => "xxh32",
        }
    }

    fn hash(self, data: &[u8]) -> u32 {
        match self {
            HashAlg::Crc32 => crc32(data),
            HashAlg::Adler32 => adler32(data),
            HashAlg::Murmur2 => murmur2(data, 0),
            HashAlg::Xxh32 => xxh32(data, 0),
        }
    }

    fn hash_xor(self, data: &[u8], key: u8) -> u32 {
        match self {
            HashAlg::Crc32 => crc32_xor(data, key),
            HashAlg::Adler32 => adler32_xor(data, key),
            HashAlg::Murmur2 => murmur2_xor(data, key, 0),
            HashAlg::Xxh32 => xxh32_xor(data, key, 0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexSizeMode {
    AbsoluteDataStart,

    RelativeSize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryWidth {
    Meta18,
    Meta22,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LenMap {
    V000,

    V004,

    V010,

    V500,
}

impl LenMap {
    fn table(self) -> &'static [u8; 256] {
        match self {
            LenMap::V000 => &NAME_LEN_TABLE_00,
            LenMap::V004 => &NAME_LEN_TABLE_04,
            LenMap::V010 => &NAME_LEN_TABLE_10,
            LenMap::V500 => &NAME_LEN_TABLE_V500,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct YpfProfile {
    pub index_size: IndexSizeMode,
    pub entry_width: EntryWidth,
    pub name_hash: HashAlg,
    pub data_hash: HashAlg,

    pub name_key: u8,
    pub len_map: LenMap,
}

impl YpfProfile {
    pub fn meta_len(self) -> usize {
        match self.entry_width {
            EntryWidth::Meta18 => LEGACY_ENTRY_META_LEN,
            EntryWidth::Meta22 => ENTRY_META_LEN,
        }
    }

    pub fn offset_u64(self) -> bool {
        self.entry_width == EntryWidth::Meta22
    }

    pub fn describe(self) -> String {
        format!(
            "index={:?} meta={} name={} data={} key={:#04x} table={:?}",
            self.index_size,
            self.meta_len(),
            self.name_hash.as_str(),
            self.data_hash.as_str(),
            self.name_key,
            self.len_map
        )
    }
}

pub fn candidate_profiles() -> Vec<YpfProfile> {
    let index_modes = [
        IndexSizeMode::AbsoluteDataStart,
        IndexSizeMode::RelativeSize,
    ];
    let families = [
        (EntryWidth::Meta22, HashAlg::Murmur2, HashAlg::Murmur2),
        (EntryWidth::Meta18, HashAlg::Crc32, HashAlg::Adler32),
        (EntryWidth::Meta18, HashAlg::Adler32, HashAlg::Adler32),
    ];
    let len_maps = [LenMap::V000, LenMap::V004, LenMap::V010, LenMap::V500];

    let mut out = Vec::with_capacity(2 * families.len() * len_maps.len());
    for index_size in index_modes {
        for (entry_width, name_hash, data_hash) in families {
            for len_map in len_maps {
                out.push(YpfProfile {
                    index_size,
                    entry_width,
                    name_hash,
                    data_hash,
                    name_key: 0xff,
                    len_map,
                });
            }
        }
    }
    out
}

fn index_len_for(mode: IndexSizeMode, dir_or_index: u32, file_len: u64) -> Option<usize> {
    let len = match mode {
        IndexSizeMode::AbsoluteDataStart => (dir_or_index as usize).checked_sub(HEADER_LEN)?,
        IndexSizeMode::RelativeSize => dir_or_index as usize,
    };
    if len == 0 || len > MAX_INDEX_BYTES {
        return None;
    }
    if HEADER_LEN as u64 + len as u64 > file_len {
        return None;
    }
    Some(len)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YpfDialect {
    HashedLen { index_start: usize, name_key: u8 },

    Crc32U32 { index_start: usize, name_key: u8 },

    Other { index_start: usize, name_key: u8 },

    NulXor { index_start: usize, key: u8 },

    Empty,
}

impl YpfDialect {
    pub fn as_str(self) -> &'static str {
        match self {
            YpfDialect::HashedLen { .. } => "hashed-len",
            YpfDialect::Crc32U32 { .. } => "crc32-u32",
            YpfDialect::Other { .. } => "other",
            YpfDialect::NulXor { .. } => "nul-xor",
            YpfDialect::Empty => "empty",
        }
    }

    pub fn is_verified(self) -> bool {
        matches!(
            self,
            YpfDialect::HashedLen {
                index_start: INDEX_START,
                name_key: 0xff,
            } | YpfDialect::Crc32U32 {
                index_start: INDEX_START,
                name_key: 0xff,
            } | YpfDialect::Other {
                index_start: INDEX_START,
                name_key: 0xff,
            }
        )
    }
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

    pub name_hash_alg: HashAlg,

    pub file_type: u8,

    pub compressed: bool,
    pub uncompressed_size: u32,

    pub compressed_size: u32,

    pub data_offset: u64,

    pub unknown0: u32,

    pub payload_hash: u32,

    pub data_hash_alg: HashAlg,

    pub raw_tail: Vec<u8>,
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

    pub profile: YpfProfile,

    pub meta_len: usize,

    pub type_counts: Vec<(u8, usize)>,

    pub compressed_entries: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChecksumPolicy {
    #[default]
    Strict,

    Loose,
}

impl std::fmt::Debug for YpfSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("YpfSource")
            .field("path", &self.path)
            .field("codec", &self.codec)
            .field("base_offset", &self.base_offset)
            .field("header", &self.header)
            .field("dialect", &self.dialect)
            .field("stats", &self.stats)
            .field("entries", &self.entries.len())
            .field("warnings", &self.warnings.len())
            .finish()
    }
}

#[derive(Clone, Debug)]
pub struct RawEntry {
    name_enc: Vec<u8>,

    pub name: Vec<u8>,
    name_hash: u32,
    name_hash_ok: bool,
    file_type: u8,
    compressed: bool,
    uncompressed_size: u32,
    compressed_size: u32,

    pub data_offset: u64,
    pub unknown0: u32,
    pub payload_hash: u32,
}

#[derive(Debug)]
pub struct Candidate {
    profile: YpfProfile,

    index_len: usize,
    pub entries: Vec<RawEntry>,
    consumed: usize,
    pub closed: bool,
    pub name_hash_matches: usize,
    pub name_key: u8,
    type_counts: Vec<(u8, usize)>,
    compressed_entries: usize,

    bad_compression: Option<(usize, u8)>,

    pub reject: Option<(usize, String)>,
}

impl Candidate {
    fn usable(&self) -> bool {
        self.closed && self.reject.is_none() && self.bad_compression.is_none()
    }

    pub fn full(&self) -> bool {
        self.usable() && self.name_hash_matches == self.entries.len()
    }

    fn reject_detail(&self) -> String {
        match &self.reject {
            Some((at, reason)) => format!("{reason} (at {at:#x})"),
            None => format!(
                "index closed but candidate is not usable (name hashes {}/{})",
                self.name_hash_matches,
                self.entries.len()
            ),
        }
    }
}

fn summarize_failures(failures: &[String]) -> String {
    if failures.is_empty() {
        return "no candidate index length fit".to_string();
    }
    let mut out = failures
        .iter()
        .take(4)
        .cloned()
        .collect::<Vec<_>>()
        .join(" | ");
    if failures.len() > 4 {
        out.push_str(&format!(" | … {} more", failures.len() - 4));
    }
    out
}

type LayoutOutcome = (
    YpfDialect,
    YpfProfile,
    u32,
    Vec<YpfEntryInfo>,
    YpfParseStats,
    Vec<Diag>,
);

fn dialect_for(profile: YpfProfile, name_key: u8) -> YpfDialect {
    match (profile.entry_width, profile.name_hash) {
        (EntryWidth::Meta22, HashAlg::Murmur2) => YpfDialect::HashedLen {
            index_start: INDEX_START,
            name_key,
        },
        (EntryWidth::Meta18, HashAlg::Crc32) => YpfDialect::Crc32U32 {
            index_start: INDEX_START,
            name_key,
        },
        _ => YpfDialect::Other {
            index_start: INDEX_START,
            name_key,
        },
    }
}

fn detect_name_key(entries: &[RawEntry], alg: HashAlg, hint: u8, exhaustive: bool) -> u8 {
    let mut candidates: Vec<u8> = Vec::with_capacity(260);
    for key in [hint, 0xff, 0xc9, 0xbf] {
        if !candidates.contains(&key) {
            candidates.push(key);
        }
    }
    if let Some(first) = entries.first() {
        let enc = &first.name_enc;
        if enc.len() >= 4 {
            candidates.push(enc[enc.len() - 4] ^ b'.');
        }
    }
    if exhaustive {
        candidates.extend((0u16..=255u16).map(|k| k as u8));
    }

    let mut best_key = hint;
    let mut best_score = None;
    let mut seen = [false; 256];
    for key in candidates {
        if seen[key as usize] {
            continue;
        }
        seen[key as usize] = true;
        let score = entries
            .iter()
            .filter(|e| alg.hash_xor(&e.name_enc, key) == e.name_hash)
            .count();
        let better = match best_score {
            None => true,
            Some(current) => {
                score > current
                    || (score == current && best_key != hint && (key == hint || key < best_key))
            }
        };
        if better {
            best_score = Some(score);
            best_key = key;
        }
        if score == entries.len() {
            return key;
        }
    }
    best_key
}

pub fn decompress_payload(
    raw: &[u8],
    expected: u32,
    origin: &[u8],
    offset: u64,
) -> Result<Vec<u8>, Diag> {
    let zlib_error = match zlib_payload(raw, expected) {
        Ok(out) => return Ok(out),
        Err(error) => error,
    };

    let raw_zlib_error = if looks_like_zlib_header(raw) {
        match zlib_header_raw_payload(raw, expected) {
            Ok(out) => return Ok(out),
            Err(error) => Some(error),
        }
    } else {
        None
    };
    let snappy_error = match snappy_payload(raw, expected) {
        Ok(out) => return Ok(out),
        Err(error) => error,
    };
    let wz_note = match wz_unscramble(raw) {
        Some(unscrambled) => {
            if let Ok(out) = zlib_payload(&unscrambled, expected) {
                return Ok(out);
            }
            if let Ok(out) = zlib_header_raw_payload(&unscrambled, expected) {
                return Ok(out);
            }
            if let Ok(out) = snappy_payload(&unscrambled, expected) {
                return Ok(out);
            }
            "; zlib/snappy still does not close after the wz inverse transform"
        }
        None => "",
    };
    let raw_zlib_note = raw_zlib_error
        .map(|error| format!("; zlib(no-adler): {error}"))
        .unwrap_or_default();
    Err(Diag::fatal(code::vfs::YPF_DECOMPRESS, Boundary::Data)
        .at_data(origin.to_vec(), offset)
        .with_detail(format!(
            "zlib: {zlib_error}{raw_zlib_note}; snappy: {snappy_error}{wz_note}"
        )))
}

pub fn looks_like_zlib_header(raw: &[u8]) -> bool {
    raw.len() >= 2
        && raw[0] & 0x0f == 8
        && raw[0] >> 4 <= 7
        && raw[1] & 0x20 == 0
        && u16::from_be_bytes([raw[0], raw[1]]) % 31 == 0
}

fn snappy_payload(raw: &[u8], expected: u32) -> Result<Vec<u8>, String> {
    match yu_format::snappy::decompress(raw, expected) {
        Ok(out) if out.len() as u64 == u64::from(expected) => Ok(out),
        Ok(out) => Err(format!(
            "decompressed {} bytes, index declares {}",
            out.len(),
            expected
        )),
        Err(error) => Err(error),
    }
}

fn wz_unscramble(raw: &[u8]) -> Option<Vec<u8>> {
    if raw.len() < 8 {
        return None;
    }
    let d0 = u32::from_le_bytes(raw[0..4].try_into().ok()?);
    if d0 & 0xff != 0x5a {
        return None;
    }
    let mut out = raw.to_vec();
    out[0..4].copy_from_slice(&(d0 ^ 0x0040_fb22).to_le_bytes());
    let d1 = u32::from_le_bytes(raw[4..8].try_into().ok()?) ^ raw.len() as u32;
    out[4..8].copy_from_slice(&d1.to_le_bytes());
    Some(out)
}

fn find_embedded_ypf(file: &mut File, file_len: u64, path: &Path) -> Result<Option<u64>, Diag> {
    const CHUNK: usize = 1 << 20;
    let mut buf = vec![0u8; CHUNK + 8];
    let mut pos = 0u64;
    while pos < file_len {
        let want = ((file_len - pos) as usize).min(CHUNK + 8);
        file.seek(SeekFrom::Start(pos))
            .map_err(|e| io_error(path, e))?;
        file.read_exact(&mut buf[..want])
            .map_err(|e| io_error(path, e))?;

        let mut start = 0usize;
        while start + 4 <= want {
            let Some(rel) = buf[start..want].windows(4).position(|w| w == b"YSER") else {
                break;
            };
            let at = start + rel;
            if at + 8 <= want {
                let hs = u32::from_le_bytes(buf[at + 4..at + 8].try_into().unwrap());
                if hs > 0 && hs < 0x0100_0000 {
                    let candidate = pos + at as u64 + u64::from(hs);
                    if candidate.checked_add(4).is_some_and(|end| end <= file_len) {
                        file.seek(SeekFrom::Start(candidate))
                            .map_err(|e| io_error(path, e))?;
                        let mut magic = [0u8; 4];
                        file.read_exact(&mut magic).map_err(|e| io_error(path, e))?;
                        if magic == YPF_MAGIC {
                            return Ok(Some(candidate));
                        }
                    }
                }
            }
            start = at + 1;
        }
        if want < CHUNK + 8 {
            break;
        }
        pos += CHUNK as u64;
    }
    Ok(None)
}

fn io_error(path: &Path, error: std::io::Error) -> Diag {
    Diag::fatal(code::vfs::IO, Boundary::Data)
        .at_data(path_bytes(path), 0)
        .with_detail(error.to_string())
}

fn path_bytes(path: &Path) -> Vec<u8> {
    path.to_string_lossy().as_bytes().to_vec()
}
