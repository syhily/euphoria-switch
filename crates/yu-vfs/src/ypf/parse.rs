use std::collections::BTreeMap;

use crate::ypf::HEADER_LEN;
use crate::ypf::INDEX_START;
use crate::ypf::LEGACY_ENTRY_META_LEN;
use crate::ypf::LEGACY_REPACK_TAIL_PER_ENTRY;
use crate::ypf::candidate::Candidate;
use crate::ypf::candidate::RawEntry;
use crate::ypf::candidate::detect_name_key;
use crate::ypf::profile::YpfProfile;

pub fn parse_index(
    block: &[u8],
    entry_count: u32,
    data_start: u32,
    file_len: u64,
    profile: YpfProfile,
    loose: bool,
) -> Candidate {
    let table = profile.len_map.table();
    let meta = profile.meta_len();
    let step_extra = meta + 5;
    let skip = INDEX_START - HEADER_LEN;
    let mut pos = skip;

    let capacity = (entry_count as usize).min(block.len() / step_extra + 1);
    let mut entries = Vec::with_capacity(capacity);
    let mut compressed_entries = 0;
    let mut type_counts: BTreeMap<u8, usize> = BTreeMap::new();
    let mut bad_compression = None;
    let mut reject: Option<(usize, String)> = None;
    let mut zero_padded = false;
    let mut legacy_tail_ignored = false;
    let mut loose_tail_ignored = false;

    for i in 0..entry_count as usize {
        let Some(head) = pos.checked_add(5) else {
            reject = Some((pos, format!("entry {i} offset overflow")));
            break;
        };
        if head > block.len() {
            reject = Some((pos, format!("truncated at entry {i} (offset {pos:#x})")));
            break;
        }
        let name_hash = u32::from_le_bytes(block[pos..pos + 4].try_into().unwrap());
        let len_enc = block[pos + 4];
        let name_len = table[((0xffu16 - len_enc as u16) & 0xff) as usize] as usize;
        let name_start = head;
        let Some(name_end) = name_start.checked_add(name_len) else {
            reject = Some((name_start, format!("entry {i} name length overflow")));
            break;
        };
        let Some(meta_end) = name_end.checked_add(meta) else {
            reject = Some((name_end, format!("entry {i} meta length overflow")));
            break;
        };
        if meta_end > block.len() {
            reject = Some((
                name_end,
                format!(
                    "entry {i} truncated: nameLen {name_len}, need {meta_end:#x}, block {}",
                    block.len()
                ),
            ));
            break;
        }
        let name_enc = block[name_start..name_end].to_vec();
        let file_type = block[name_end];
        let compression = block[name_end + 1];
        let uncompressed_size = u32::from_le_bytes(block[name_end + 2..name_end + 6].try_into().unwrap());
        let compressed_size = u32::from_le_bytes(block[name_end + 6..name_end + 10].try_into().unwrap());
        let (data_offset, unknown0, payload_hash) = if profile.offset_u64() {
            let low = u32::from_le_bytes(block[name_end + 10..name_end + 14].try_into().unwrap());
            let high = u32::from_le_bytes(block[name_end + 14..name_end + 18].try_into().unwrap());
            let checksum = u32::from_le_bytes(block[name_end + 18..name_end + 22].try_into().unwrap());
            ((u64::from(high) << 32) | u64::from(low), high, checksum)
        } else {
            let off = u32::from_le_bytes(block[name_end + 10..name_end + 14].try_into().unwrap());
            let checksum = u32::from_le_bytes(block[name_end + 14..name_end + 18].try_into().unwrap());
            (u64::from(off), 0, checksum)
        };
        pos = meta_end;

        if name_enc.is_empty() {
            reject = Some((name_start, format!("entry {i} has an empty name")));
            break;
        }
        *type_counts.entry(file_type).or_insert(0) += 1;

        if compression == 1 {
            compressed_entries += 1;
        }
        entries.push(RawEntry {
            name_enc,
            name: Vec::new(),
            name_hash,
            name_hash_ok: false,
            file_type,
            compressed: compression == 1,
            uncompressed_size,
            compressed_size,
            data_offset,
            unknown0,
            payload_hash,
        });

        if compression > 1 {
            if bad_compression.is_none() {
                bad_compression = Some((i, compression));
            }
            continue;
        }
        if compression == 0 && compressed_size != uncompressed_size {
            reject = Some((
                name_end,
                format!(
                    "entry {i}: stored sizes differ ({} != {})",
                    compressed_size, uncompressed_size
                ),
            ));
            break;
        }
        if compressed_size > 0 {
            let end = data_offset.checked_add(u64::from(compressed_size));
            if data_offset < u64::from(data_start) || end.is_none_or(|e| e > file_len) {
                reject = Some((
                    name_end,
                    format!(
                        "entry {i}: payload {data_offset:#x}+{} outside data area",
                        compressed_size
                    ),
                ));
                break;
            }
        }
        if compressed_size == 0 && data_offset != 0 && data_offset < u64::from(data_start) {
            reject = Some((name_end, format!("entry {i}: empty payload offset {data_offset:#x}")));
            break;
        }
    }

    if reject.is_none() && pos != block.len() {
        let tail = &block[pos..];
        let complete = entries.len() == entry_count as usize;
        let zero_padding = complete && !tail.is_empty() && tail.len() <= 7 && tail.iter().all(|&b| b == 0);
        let legacy_repack_tail = complete
            && profile.meta_len() == LEGACY_ENTRY_META_LEN
            && tail.len() == entry_count as usize * LEGACY_REPACK_TAIL_PER_ENTRY;
        if zero_padding {
            zero_padded = true;
        } else if legacy_repack_tail {
            legacy_tail_ignored = true;
        } else if loose && complete {
            loose_tail_ignored = true;
        } else {
            reject = Some((
                pos,
                format!(
                    "index walk ended at {pos:#x}, expected {:#x} (delta {})",
                    block.len(),
                    block.len() as i64 - pos as i64
                ),
            ));
        }
    }

    let exhaustive = reject.is_none() && entries.len() == entry_count as usize;
    let mut name_hash_matches = 0usize;
    let mut name_key = profile.name_key;
    if !entries.is_empty() {
        name_key = detect_name_key(&entries, profile.name_hash, profile.name_key, exhaustive);
        for entry in &mut entries {
            entry.name_hash_ok = profile.name_hash.hash_xor(&entry.name_enc, name_key) == entry.name_hash;
            if entry.name_hash_ok {
                name_hash_matches += 1;
            }
            let mut name = std::mem::take(&mut entry.name_enc);
            for b in &mut name {
                *b ^= name_key;
            }
            entry.name = name;
        }
    }

    Candidate {
        profile,
        index_len: block.len(),
        entries,
        consumed: pos.saturating_sub(skip),
        closed: (pos == block.len() || zero_padded || legacy_tail_ignored || loose_tail_ignored) && reject.is_none(),
        name_hash_matches,
        name_key,
        type_counts: type_counts.into_iter().collect(),
        compressed_entries,
        bad_compression,
        reject,
    }
}
