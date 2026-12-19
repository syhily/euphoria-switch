use super::*;

#[derive(Clone, Debug)]
pub struct RawEntry {
    pub(super) name_enc: Vec<u8>,

    pub name: Vec<u8>,
    pub(super) name_hash: u32,
    pub(super) name_hash_ok: bool,
    pub(super) file_type: u8,
    pub(super) compressed: bool,
    pub(super) uncompressed_size: u32,
    pub(super) compressed_size: u32,

    pub data_offset: u64,
    pub unknown0: u32,
    pub payload_hash: u32,
}

#[derive(Debug)]
pub struct Candidate {
    pub(super) profile: YpfProfile,

    pub(super) index_len: usize,
    pub entries: Vec<RawEntry>,
    pub(super) consumed: usize,
    pub closed: bool,
    pub name_hash_matches: usize,
    pub name_key: u8,
    pub(super) type_counts: Vec<(u8, usize)>,
    pub(super) compressed_entries: usize,

    pub(super) bad_compression: Option<(usize, u8)>,

    pub reject: Option<(usize, String)>,
}

impl Candidate {
    pub(super) fn usable(&self) -> bool {
        self.closed && self.reject.is_none() && self.bad_compression.is_none()
    }

    pub fn full(&self) -> bool {
        self.usable() && self.name_hash_matches == self.entries.len()
    }

    pub(super) fn reject_detail(&self) -> String {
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

pub(super) fn summarize_failures(failures: &[String]) -> String {
    if failures.is_empty() {
        return "no candidate index length fit".to_string();
    }
    let mut out = failures.iter().take(4).cloned().collect::<Vec<_>>().join(" | ");
    if failures.len() > 4 {
        out.push_str(&format!(" | … {} more", failures.len() - 4));
    }
    out
}

pub(super) type LayoutOutcome = (YpfDialect, YpfProfile, u32, Vec<YpfEntryInfo>, YpfParseStats, Vec<Diag>);

pub(super) fn dialect_for(profile: YpfProfile, name_key: u8) -> YpfDialect {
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

pub(super) fn detect_name_key(entries: &[RawEntry], alg: HashAlg, hint: u8, exhaustive: bool) -> u8 {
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
                score > current || (score == current && best_key != hint && (key == hint || key < best_key))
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

pub fn decompress_payload(raw: &[u8], expected: u32, origin: &[u8], offset: u64) -> Result<Vec<u8>, Diag> {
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

pub(super) fn snappy_payload(raw: &[u8], expected: u32) -> Result<Vec<u8>, String> {
    match yu_format::snappy::decompress(raw, expected) {
        Ok(out) if out.len() as u64 == u64::from(expected) => Ok(out),
        Ok(out) => Err(format!("decompressed {} bytes, index declares {}", out.len(), expected)),
        Err(error) => Err(error),
    }
}

pub(super) fn wz_unscramble(raw: &[u8]) -> Option<Vec<u8>> {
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

pub(super) fn find_embedded_ypf(file: &mut File, file_len: u64, path: &Path) -> Result<Option<u64>, Diag> {
    const CHUNK: usize = 1 << 20;
    let mut buf = vec![0u8; CHUNK + 8];
    let mut pos = 0u64;
    while pos < file_len {
        let want = ((file_len - pos) as usize).min(CHUNK + 8);
        file.seek(SeekFrom::Start(pos)).map_err(|e| io_error(path, e))?;
        file.read_exact(&mut buf[..want]).map_err(|e| io_error(path, e))?;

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
                        file.seek(SeekFrom::Start(candidate)).map_err(|e| io_error(path, e))?;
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

pub(super) fn io_error(path: &Path, error: std::io::Error) -> Diag {
    Diag::fatal(code::vfs::IO, Boundary::Data)
        .at_data(path_bytes(path), 0)
        .with_detail(error.to_string())
}

pub(super) fn path_bytes(path: &Path) -> Vec<u8> {
    path.to_string_lossy().as_bytes().to_vec()
}
