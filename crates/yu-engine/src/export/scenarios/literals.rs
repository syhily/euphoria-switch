use yu_vfs::DataSource;
use yu_vfs::LookupKey;

use crate::Failure;
use crate::export::AUTO_SAMPLE_BYTES;
use crate::export::is_text_sample;
use crate::export::scenarios::find_scenario_dirs;
use crate::export::scenarios::scenario_variant;
use crate::export::scenarios::walk_files;
use crate::export::trim_ascii;
use crate::project::CODEC;
pub(in crate::export) fn scenario_text_samples(source: &dyn DataSource) -> Result<Vec<Vec<u8>>, Failure> {
    let mut dirs = Vec::new();
    find_scenario_dirs(source, &[], "", 0, None, &mut dirs)?;
    let mut out = Vec::new();
    let mut bytes = 0usize;
    let mut files_seen = 0usize;
    for (display, dir_bytes) in dirs {
        if scenario_variant(&display, yu_format::Codec::Cp932).0 != "base" {
            continue;
        }
        let mut files = Vec::new();
        walk_files(source, &dir_bytes, &display, 0, &mut files)?;
        for (_, name_bytes) in files {
            if files_seen >= 16 {
                return Ok(out);
            }
            files_seen += 1;
            let Ok(key) = LookupKey::new(&name_bytes, CODEC) else {
                continue;
            };
            let Ok(data) = source.open(&key) else {
                continue;
            };
            for raw in data.split(|b| *b == b'\n') {
                let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
                let trimmed = trim_ascii(raw);
                if trimmed.is_empty()
                    || trimmed[0] == b'#'
                    || trimmed.starts_with(b"//")
                    || trimmed.starts_with(b"/*")
                    || trimmed.starts_with(b"*/")
                {
                    continue;
                }
                let text = if trimmed[0] == 0x5c {
                    let Some(close) = trimmed.iter().rposition(|b| *b == b')') else {
                        continue;
                    };
                    trim_ascii(&trimmed[close + 1..])
                } else {
                    trimmed
                };
                if is_text_sample(text) {
                    out.push(text.to_vec());
                    bytes += text.len();
                    if bytes >= AUTO_SAMPLE_BYTES {
                        return Ok(out);
                    }
                }
            }
        }
    }
    Ok(out)
}

pub(in crate::export) fn window_payload<'a>(window: &[u8; 12], args: &'a [u8]) -> Option<&'a [u8]> {
    let len = u32::from_le_bytes(window[4..8].try_into().ok()?) as usize;
    let off = u32::from_le_bytes(window[8..12].try_into().ok()?) as usize;
    if len == 0 {
        return None;
    }
    args.get(off..off.checked_add(len)?)
}

pub(in crate::export) fn group_literal_bytes<'a>(
    group: &yu_format::script::ystb::Group,
    args: &'a [u8],
    codec: yu_format::Codec,
) -> Vec<(usize, usize, &'a [u8])> {
    let mut out = Vec::new();
    for (window_index, window) in group.windows.iter().enumerate() {
        let Some(payload) = window_payload(&window.bytes, args) else {
            continue;
        };
        if payload.first() != Some(&b'M') {
            continue;
        }
        for (segment, bytes) in quoted_segments(codec, payload).into_iter().enumerate() {
            out.push((window_index, segment, bytes));
        }
    }
    out
}

pub fn quoted_segments<'a>(codec: yu_format::Codec, payload: &'a [u8]) -> Vec<&'a [u8]> {
    yu_format::script::literal::segments(payload, codec)
        .into_iter()
        .map(|(_, bytes)| bytes)
        .collect()
}

pub fn text_quoted_segments(bytes: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let quote = bytes[i];
        if matches!(quote, b'"' | b'\'' | b'`') {
            let start = i + 1;
            i += 1;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            out.push(&bytes[start..i]);
        }
        i += 1;
    }
    out
}

pub(in crate::export) fn group_literals(
    group: &yu_format::script::ystb::Group,
    args: &[u8],
    codec: yu_format::Codec,
    tunnel: Option<&yu_format::text::TunnelTable>,
) -> Vec<String> {
    group_literal_bytes(group, args, codec)
        .into_iter()
        .map(|(_, _, raw)| decode_text(codec, tunnel, raw).0)
        .collect()
}

pub fn group_arg_literals(
    group: &yu_format::script::ystb::Group,
    args: &[u8],
    codec: yu_format::Codec,
    tunnel: Option<&yu_format::text::TunnelTable>,
) -> Vec<Option<String>> {
    let mut out = Vec::new();
    for window in group.windows.iter().skip(1) {
        if window.bytes[4..8] == [0, 0, 0, 0] {
            continue;
        }
        let literal = window_payload(&window.bytes, args)
            .filter(|payload| payload.first() == Some(&b'M'))
            .and_then(|payload| quoted_segments(codec, payload).into_iter().next())
            .map(|raw| decode_text(codec, tunnel, raw).0);
        out.push(literal);
    }
    out
}

pub(in crate::export) fn decode_text(
    codec: yu_format::Codec,
    tunnel: Option<&yu_format::text::TunnelTable>,
    bytes: &[u8],
) -> (String, usize) {
    let (chars, invalid) = match tunnel {
        Some(tunnel) => yu_format::text::TextCodec::with_tunnel(codec, tunnel).decode_lossy(bytes),
        None => codec.decode_lossy(bytes),
    };
    (chars.into_iter().collect(), invalid)
}

pub(in crate::export) fn text_literal_ok(text: &str, invalid: usize) -> bool {
    if invalid > 0 || text.is_empty() || text.starts_with("es.") {
        return false;
    }

    if text.len() == 1 && text.is_ascii() && !text.chars().next().unwrap().is_ascii_alphanumeric() {
        return false;
    }
    if text
        .chars()
        .any(|c| c.is_control() && c != '\t' && c != '\r' && c != '\n')
    {
        return false;
    }

    if text.contains('\u{5C}') || text.contains('/') {
        return false;
    }

    if text.contains('.')
        && text
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_' || c == '.')
    {
        return false;
    }
    true
}

pub(in crate::export) fn looks_binary(bytes: &[u8]) -> bool {
    bytes.len() > 4096
        || bytes
            .iter()
            .any(|b| *b < 0x20 && *b != b'\t' && *b != b'\r' && *b != b'\n')
}
