use crate::ypf::ENTRY_META_LEN;
use crate::ypf::HEADER_LEN;
use crate::ypf::INDEX_START;
use crate::ypf::LEGACY_ENTRY_META_LEN;
use crate::ypf::MAX_INDEX_BYTES;
use crate::ypf::hash::adler32;
use crate::ypf::hash::adler32_xor;
use crate::ypf::hash::crc32;
use crate::ypf::hash::crc32_xor;
use crate::ypf::hash::murmur2;
use crate::ypf::hash::murmur2_xor;
use crate::ypf::hash::xxh32;
use crate::ypf::hash::xxh32_xor;
use crate::ypf::name::NAME_LEN_TABLE_00;
use crate::ypf::name::NAME_LEN_TABLE_04;
use crate::ypf::name::NAME_LEN_TABLE_10;
use crate::ypf::name::NAME_LEN_TABLE_V500;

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

    pub(super) fn hash(self, data: &[u8]) -> u32 {
        match self {
            HashAlg::Crc32 => crc32(data),
            HashAlg::Adler32 => adler32(data),
            HashAlg::Murmur2 => murmur2(data, 0),
            HashAlg::Xxh32 => xxh32(data, 0),
        }
    }

    pub(super) fn hash_xor(self, data: &[u8], key: u8) -> u32 {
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
    pub(super) fn table(self) -> &'static [u8; 256] {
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
    let index_modes = [IndexSizeMode::AbsoluteDataStart, IndexSizeMode::RelativeSize];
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

pub(super) fn index_len_for(mode: IndexSizeMode, dir_or_index: u32, file_len: u64) -> Option<usize> {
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
