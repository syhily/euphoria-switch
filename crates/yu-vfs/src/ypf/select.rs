use std::path::Path;

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_diag::code;
use yu_format::Codec;

use crate::LookupKey;
use crate::ypf::HEADER_LEN;
use crate::ypf::INDEX_START;
use crate::ypf::YPF_PROFILE;
use crate::ypf::header::YpfEntryInfo;
use crate::ypf::header::YpfParseStats;
use crate::ypf::parse::ParsedIndex;

pub(super) struct SelectedLayout {
    pub data_start: u32,
    pub entries: Vec<YpfEntryInfo>,
    pub stats: YpfParseStats,
}

pub(super) fn select_layout(
    parsed: ParsedIndex,
    entry_count: u32,
    index_bytes: usize,
    codec: Codec,
    path: &Path,
) -> Result<SelectedLayout, Diag> {
    if !parsed.full() {
        let at = parsed.reject.as_ref().map(|(at, _)| *at).unwrap_or(parsed.consumed);
        if parsed.name_hash_matches > 0 {
            if let Some((i, value)) = parsed.bad_compression {
                return Err(Diag::unimplemented(code::vfs::YPF_UNSUPPORTED, Boundary::Data)
                    .at_data(path.to_string_lossy().as_bytes().to_vec(), (INDEX_START + at) as u64)
                    .with_detail(format!(
                        "entry {i} isCompressed byte {value:#04x} is not 0 (stored) or 1 (zlib)"
                    )));
            }
            return Err(Diag::fatal(code::vfs::YPF_BAD_ENTRY, Boundary::Data)
                .at_data(path.to_string_lossy().as_bytes().to_vec(), (INDEX_START + at) as u64)
                .with_detail(parsed.reject_detail()));
        }
        return Err(Diag::unimplemented(code::vfs::YPF_UNKNOWN_DIALECT, Boundary::Data)
            .at_data(path.to_string_lossy().as_bytes().to_vec(), (INDEX_START + at) as u64)
            .with_detail(format!(
                "YPF index does not match the 474 format (matched {}/{} name hashes): {}",
                parsed.name_hash_matches,
                parsed.entries.len(),
                parsed.reject_detail()
            )));
    }

    let entry_len = parsed.entries.len();
    let mut entries = Vec::with_capacity(entry_len);
    for raw in parsed.entries {
        let normalized = LookupKey::new(&raw.name, codec)?;
        entries.push(YpfEntryInfo {
            name: raw.name,
            normalized,
            name_hash: raw.name_hash,
            name_hash_ok: raw.name_hash_ok,
            file_type: raw.file_type,
            compressed: raw.compressed,
            uncompressed_size: raw.uncompressed_size,
            compressed_size: raw.compressed_size,
            data_offset: raw.data_offset,
            payload_hash: raw.payload_hash,
        });
    }

    let stats = YpfParseStats {
        declared_entries: entry_count,
        parsed_entries: entry_len,
        index_start: INDEX_START,
        index_bytes,
        consumed_bytes: parsed.consumed,
        closed: parsed.closed,
        name_hash_matches: parsed.name_hash_matches,
        name_key: YPF_PROFILE.name_key,
        meta_len: YPF_PROFILE.meta_len(),
        type_counts: parsed.type_counts,
        compressed_entries: parsed.compressed_entries,
    };
    let data_start = (HEADER_LEN + index_bytes) as u32;
    Ok(SelectedLayout {
        data_start,
        entries,
        stats,
    })
}
