use crate::LookupKey;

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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChecksumPolicy {
    #[default]
    Strict,

    Loose,
}
