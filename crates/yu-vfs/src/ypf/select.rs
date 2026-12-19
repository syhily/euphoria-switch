use std::path::Path;

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_diag::code;
use yu_format::Codec;

use crate::LookupKey;
use crate::ypf::HEADER_LEN;
use crate::ypf::INDEX_START;
use crate::ypf::candidate::Candidate;
use crate::ypf::candidate::LayoutOutcome;
use crate::ypf::candidate::dialect_for;
use crate::ypf::candidate::path_bytes;
use crate::ypf::candidate::summarize_failures;
use crate::ypf::header::YpfEntryInfo;
use crate::ypf::header::YpfParseStats;
use crate::ypf::parse::parse_index;
use crate::ypf::profile::YpfProfile;
use crate::ypf::profile::index_len_for;

pub(super) struct IndexRegion<'a> {
    pub bytes: &'a [u8],
    pub entry_count: u32,
    pub dir_or_index: u32,
    pub file_len: u64,
}

pub(super) fn select_layout(
    region: IndexRegion<'_>,
    profiles: &[YpfProfile],
    codec: Codec,
    path: &Path,
    loose: bool,
) -> Result<LayoutOutcome, Diag> {
    let IndexRegion {
        bytes: block,
        entry_count,
        dir_or_index,
        file_len,
    } = region;
    let mut best: Option<Candidate> = None;
    let mut failures: Vec<String> = Vec::new();

    for &profile in profiles {
        let Some(index_len) = index_len_for(profile.index_size, dir_or_index, file_len) else {
            failures.push(format!("{}: index size does not fit", profile.describe()));
            continue;
        };
        if index_len > block.len() {
            failures.push(format!(
                "{}: index block {index_len} > read {}",
                profile.describe(),
                block.len()
            ));
            continue;
        }
        let min_step = profile.meta_len() + 5;
        if index_len / min_step < entry_count as usize {
            failures.push(format!(
                "{}: {entry_count} entries cannot fit in {index_len} bytes",
                profile.describe()
            ));
            continue;
        }
        let data_start = (HEADER_LEN + index_len) as u32;
        let candidate = parse_index(&block[..index_len], entry_count, data_start, file_len, profile, loose);
        if candidate.full() {
            best = Some(candidate);
            break;
        }
        failures.push(format!("{}: {}", profile.describe(), candidate.reject_detail()));
        let better = match &best {
            None => true,
            Some(current) => {
                candidate.name_hash_matches > current.name_hash_matches
                    || (candidate.name_hash_matches == current.name_hash_matches
                        && candidate.usable()
                        && !current.usable())
            }
        };
        if better {
            best = Some(candidate);
        }
    }

    let Some(candidate) = best else {
        return Err(Diag::unimplemented(code::vfs::YPF_UNKNOWN_DIALECT, Boundary::Data)
            .at_data(path_bytes(path), INDEX_START as u64)
            .with_detail(format!(
                "no YPF profile validated; tried: {}",
                summarize_failures(&failures)
            )));
    };

    if !candidate.full() {
        let at = candidate
            .reject
            .as_ref()
            .map(|(at, _)| *at)
            .unwrap_or(candidate.consumed);

        if candidate.name_hash_matches > 0 {
            if let Some((i, value)) = candidate.bad_compression {
                return Err(Diag::unimplemented(
                    code::vfs::YPF_UNSUPPORTED,
                    Boundary::Data,
                )
                .at_data(path_bytes(path), (INDEX_START + at) as u64)
                .with_detail(format!(
                    "entry {i} isCompressed byte {value:#04x} is not 0 (stored) or 1 (zlib); semantics unknown, refusing to guess"
                )));
            }
            let reason = candidate.reject_detail();
            return Err(Diag::fatal(code::vfs::YPF_BAD_ENTRY, Boundary::Data)
                .at_data(path_bytes(path), (INDEX_START + at) as u64)
                .with_detail(format!("{}: {reason}", candidate.profile.describe())));
        }
        let reason = candidate.reject_detail();
        return Err(Diag::unimplemented(code::vfs::YPF_UNKNOWN_DIALECT, Boundary::Data)
            .at_data(path_bytes(path), (INDEX_START + at) as u64)
            .with_detail(format!(
                "no YPF profile validated (best candidate matched {}/{} name hashes): {reason}; tried: {}",
                candidate.name_hash_matches,
                candidate.entries.len(),
                summarize_failures(&failures)
            )));
    }

    let profile = candidate.profile;
    let entry_len = candidate.entries.len();
    let name_key = candidate.name_key;
    let mismatches = candidate.entries.iter().filter(|e| !e.name_hash_ok).count();

    let mut entries = Vec::with_capacity(entry_len);
    for raw in candidate.entries {
        let normalized = LookupKey::new(&raw.name, codec)?;
        entries.push(YpfEntryInfo {
            name: raw.name,
            normalized,
            name_hash: raw.name_hash,
            name_hash_ok: raw.name_hash_ok,
            name_hash_alg: profile.name_hash,
            file_type: raw.file_type,
            compressed: raw.compressed,
            uncompressed_size: raw.uncompressed_size,
            compressed_size: raw.compressed_size,
            data_offset: raw.data_offset,
            unknown0: raw.unknown0,
            payload_hash: raw.payload_hash,
            data_hash_alg: profile.data_hash,
            raw_tail: Vec::new(),
        });
    }

    let mut warnings = Vec::new();
    if mismatches > 0 {
        warnings.push(
            Diag::recoverable(code::vfs::YPF_HASH_MISMATCH, Boundary::Data)
                .at_data(path_bytes(path), INDEX_START as u64)
                .with_detail(format!(
                    "{mismatches}/{entry_len} entries have name {} mismatch under key {name_key:#04x}; official hash lookup would miss them",
                    profile.name_hash.as_str()
                )),
        );
    }
    if name_key != 0xff {
        warnings.push(
            Diag::unimplemented(code::vfs::YPF_UNSUPPORTED, Boundary::Data)
                .at_data(path_bytes(path), INDEX_START as u64)
                .with_detail(format!(
                    "name key {name_key:#04x} differs from the engine's 0xFF; layout is not verified"
                )),
        );
    }

    let meta_len = profile.meta_len();
    let stats = YpfParseStats {
        declared_entries: entry_count,
        parsed_entries: entry_len,
        index_start: INDEX_START,
        index_bytes: candidate.index_len,
        consumed_bytes: candidate.consumed,
        closed: candidate.closed,
        name_hash_matches: candidate.name_hash_matches,
        name_key,
        profile,
        meta_len,
        type_counts: candidate.type_counts,
        compressed_entries: candidate.compressed_entries,
    };
    let data_start = (HEADER_LEN + candidate.index_len) as u32;
    Ok((
        dialect_for(profile, name_key),
        profile,
        data_start,
        entries,
        stats,
        warnings,
    ))
}
