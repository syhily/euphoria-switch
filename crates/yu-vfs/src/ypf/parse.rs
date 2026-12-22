use std::collections::BTreeMap;

use crate::ypf::ENTRY_META_LEN;
use crate::ypf::YPF_PROFILE;
use crate::ypf::name::NAME_LEN_TABLE;

#[derive(Clone, Debug)]
pub struct RawEntry {
    pub name: Vec<u8>,
    pub name_hash: u32,
    pub name_hash_ok: bool,
    pub file_type: u8,
    pub compressed: bool,
    pub uncompressed_size: u32,
    pub compressed_size: u32,
    pub data_offset: u64,
    pub payload_hash: u32,
}

#[derive(Debug)]
pub struct ParsedIndex {
    pub entries: Vec<RawEntry>,
    pub consumed: usize,
    pub closed: bool,
    pub name_hash_matches: usize,
    pub type_counts: Vec<(u8, usize)>,
    pub compressed_entries: usize,
    pub bad_compression: Option<(usize, u8)>,
    pub reject: Option<(usize, String)>,
}

impl ParsedIndex {
    pub fn full(&self) -> bool {
        self.closed
            && self.reject.is_none()
            && self.bad_compression.is_none()
            && self.name_hash_matches == self.entries.len()
    }

    pub fn reject_detail(&self) -> String {
        match &self.reject {
            Some((at, reason)) => format!("{reason} (at {at:#x})"),
            None => format!(
                "index closed but not usable (name hashes {}/{})",
                self.name_hash_matches,
                self.entries.len()
            ),
        }
    }
}

pub fn parse_index(block: &[u8], entry_count: u32, data_start: u32, file_len: u64, loose: bool) -> ParsedIndex {
    let key = YPF_PROFILE.name_key;
    let mut pos = 0usize;
    let capacity = (entry_count as usize).min(block.len() / (ENTRY_META_LEN + 5) + 1);
    let mut entries = Vec::with_capacity(capacity);
    let mut compressed_entries = 0;
    let mut type_counts: BTreeMap<u8, usize> = BTreeMap::new();
    let mut bad_compression = None;
    let mut reject: Option<(usize, String)> = None;

    for i in 0..entry_count as usize {
        if pos.saturating_add(5) > block.len() {
            reject = Some((pos, format!("truncated at entry {i}")));
            break;
        }
        let name_hash = u32::from_le_bytes([block[pos], block[pos + 1], block[pos + 2], block[pos + 3]]);
        let len_enc = block[pos + 4];
        let name_len = usize::from(NAME_LEN_TABLE[0xffu8.wrapping_sub(len_enc) as usize]);
        let name_start = pos + 5;
        let meta_start = name_start + name_len;
        let meta_end = meta_start + ENTRY_META_LEN;
        if meta_end > block.len() {
            reject = Some((
                pos,
                format!(
                    "entry {i} truncated: nameLen {name_len}, meta end {meta_end:#x} > {:#x}",
                    block.len()
                ),
            ));
            break;
        }
        let name_enc = &block[name_start..meta_start];
        let file_type = block[meta_start];
        let compression = block[meta_start + 1];
        let uncompressed_size = u32::from_le_bytes([
            block[meta_start + 2],
            block[meta_start + 3],
            block[meta_start + 4],
            block[meta_start + 5],
        ]);
        let compressed_size = u32::from_le_bytes([
            block[meta_start + 6],
            block[meta_start + 7],
            block[meta_start + 8],
            block[meta_start + 9],
        ]);
        let data_offset = u64::from(u32::from_le_bytes([
            block[meta_start + 10],
            block[meta_start + 11],
            block[meta_start + 12],
            block[meta_start + 13],
        ]));
        let payload_hash = u32::from_le_bytes([
            block[meta_start + 14],
            block[meta_start + 15],
            block[meta_start + 16],
            block[meta_start + 17],
        ]);
        pos = meta_end;

        if name_len == 0 {
            reject = Some((name_start, format!("entry {i} has an empty name")));
            break;
        }
        *type_counts.entry(file_type).or_insert(0) += 1;
        if compression == 1 {
            compressed_entries += 1;
        }
        let name: Vec<u8> = name_enc.iter().map(|b| b ^ key).collect();
        let name_hash_ok = YPF_PROFILE.name_hash.hash(&name) == name_hash;
        entries.push(RawEntry {
            name,
            name_hash,
            name_hash_ok,
            file_type,
            compressed: compression == 1,
            uncompressed_size,
            compressed_size,
            data_offset,
            payload_hash,
        });

        if compression > 1 {
            bad_compression.get_or_insert((i, compression));
            continue;
        }
        if compression == 0 && compressed_size != uncompressed_size {
            reject = Some((
                name_start,
                format!("entry {i}: stored sizes differ ({compressed_size} != {uncompressed_size})"),
            ));
            break;
        }
        if compressed_size > 0 {
            let end = data_offset.checked_add(u64::from(compressed_size));
            if data_offset < u64::from(data_start) || end.is_none_or(|e| e > file_len) {
                reject = Some((
                    name_start,
                    format!("entry {i}: payload {data_offset:#x}+{compressed_size} outside data area"),
                ));
                break;
            }
        }
        if compressed_size == 0 && data_offset != 0 && data_offset < u64::from(data_start) {
            reject = Some((name_start, format!("entry {i}: empty payload offset {data_offset:#x}")));
            break;
        }
    }

    let zero_padding = reject.is_none()
        && entries.len() == entry_count as usize
        && pos < block.len()
        && block.len() - pos <= 7
        && block[pos..].iter().all(|&b| b == 0);
    let loose_tail = loose && reject.is_none() && entries.len() == entry_count as usize && pos < block.len();
    if reject.is_none() && pos != block.len() && !zero_padding && !loose_tail {
        reject = Some((
            pos,
            format!(
                "index walk ended at {pos:#x}, expected {:#x} (delta {})",
                block.len(),
                block.len() as i64 - pos as i64
            ),
        ));
    }

    let name_hash_matches = entries.iter().filter(|e| e.name_hash_ok).count();
    ParsedIndex {
        entries,
        consumed: pos,
        closed: (pos == block.len() || zero_padding || loose_tail) && reject.is_none(),
        name_hash_matches,
        type_counts: type_counts.into_iter().collect(),
        compressed_entries,
        bad_compression,
        reject,
    }
}
