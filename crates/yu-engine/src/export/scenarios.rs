mod export_scenarios;
pub(super) use export_scenarios::export_scenarios;
mod extract;
pub use extract::extract_macros;
pub(super) use extract::extract_scenario_lines;

use super::*;

pub(super) fn scenario_text_samples(source: &dyn DataSource) -> Result<Vec<Vec<u8>>, Failure> {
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

pub(super) fn window_payload<'a>(window: &[u8; 12], args: &'a [u8]) -> Option<&'a [u8]> {
    let len = u32::from_le_bytes(window[4..8].try_into().ok()?) as usize;
    let off = u32::from_le_bytes(window[8..12].try_into().ok()?) as usize;
    if len == 0 {
        return None;
    }
    args.get(off..off.checked_add(len)?)
}

pub(super) fn group_literal_bytes<'a>(
    group: &yu_format::Group,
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
    yu_format::literal::segments(payload, codec)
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

pub(super) fn group_literals(
    group: &yu_format::Group,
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
    group: &yu_format::Group,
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

pub(super) fn decode_text(
    codec: yu_format::Codec,
    tunnel: Option<&yu_format::text::TunnelTable>,
    bytes: &[u8],
) -> (String, usize) {
    let (chars, invalid) = match tunnel {
        Some(tunnel) => yu_format::TextCodec::with_tunnel(codec, tunnel).decode_lossy(bytes),
        None => codec.decode_lossy(bytes),
    };
    (chars.into_iter().collect(), invalid)
}

pub(super) fn text_literal_ok(text: &str, invalid: usize) -> bool {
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

pub(super) fn looks_binary(bytes: &[u8]) -> bool {
    bytes.len() > 4096
        || bytes
            .iter()
            .any(|b| *b < 0x20 && *b != b'\t' && *b != b'\r' && *b != b'\n')
}

pub(super) fn scenario_variant(
    dir: &str,
    fallback: yu_format::Codec,
) -> (String, yu_format::Codec) {
    let leaf = dir.rsplit('/').next().unwrap_or(dir);
    let lower = leaf.to_ascii_lowercase();
    if lower == "scenario" {
        ("base".into(), fallback)
    } else if lower.contains("cn") || lower.contains("chs") {
        ("cn".into(), yu_format::Codec::Gbk)
    } else if lower.contains("tw") || lower.contains("cht") {
        ("tw".into(), yu_format::Codec::Big5)
    } else {
        let variant = lower.trim_end_matches("_scenario").to_string();
        (variant, fallback)
    }
}

pub(super) fn output_rel_prefix(project: &Project, out: &Path) -> Option<Vec<u8>> {
    let out_abs = std::fs::canonicalize(out).ok()?;
    for base in [project.data_root(), project.root()] {
        let Ok(base_abs) = std::fs::canonicalize(base) else {
            continue;
        };
        if let Ok(rel) = out_abs.strip_prefix(&base_abs) {
            let text = rel.to_string_lossy().replace('\\', "/");
            if !text.is_empty() {
                return Some(text.into_bytes());
            }
        }
    }
    None
}

pub(crate) fn find_scenario_dirs(
    source: &dyn DataSource,
    dir_bytes: &[u8],
    display: &str,
    depth: usize,
    skip_prefix: Option<&[u8]>,
    out: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), Failure> {
    if depth > 3 {
        return Ok(());
    }
    let key = if dir_bytes.is_empty() {
        LookupKey::root()
    } else {
        LookupKey::new(dir_bytes, CODEC)
            .map_err(|e| Failure::runtime(format!("invalid directory key: {e}")))?
    };
    let entries = match source.list(&key) {
        Ok(entries) => entries,
        Err(diag) if diag.is_missing() => return Ok(()),
        Err(diag) => {
            return Err(Failure::runtime(format!(
                "failed to list {display}: {diag}"
            )))
        }
    };
    for entry in entries {
        if !matches!(entry.kind, EntryKind::Dir) {
            continue;
        }
        let name = display_name(&entry.name);
        let mut child = dir_bytes.to_vec();
        if !child.is_empty() {
            child.push(b'/');
        }
        child.extend_from_slice(&entry.name);
        let child_display = if display.is_empty() {
            name.clone()
        } else {
            format!("{display}/{name}")
        };
        if let Some(skip) = skip_prefix {
            let inside = child.starts_with(skip)
                && (child.len() == skip.len() || child.get(skip.len()) == Some(&b'/'));
            if inside {
                continue;
            }
        }

        let mut marker = child.clone();
        marker.extend_from_slice(b"/manifest.json");
        if LookupKey::new(&marker, CODEC)
            .map(|key| source.exists(&key))
            .unwrap_or(false)
        {
            continue;
        }
        if is_scenario_dir(&name) {
            out.push((child_display, child));
        } else {
            find_scenario_dirs(source, &child, &child_display, depth + 1, skip_prefix, out)?;
        }
    }
    Ok(())
}

pub(crate) fn walk_files(
    source: &dyn DataSource,
    dir_bytes: &[u8],
    dir_display: &str,
    depth: usize,
    out: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), Failure> {
    if depth > 3 {
        return Ok(());
    }
    let key = LookupKey::new(dir_bytes, CODEC)
        .map_err(|e| Failure::runtime(format!("invalid directory key: {e}")))?;
    let entries = match source.list(&key) {
        Ok(entries) => entries,
        Err(diag) if diag.is_missing() => return Ok(()),
        Err(diag) => {
            return Err(Failure::runtime(format!(
                "failed to list {dir_display}: {diag}"
            )))
        }
    };
    for entry in entries {
        let mut child = dir_bytes.to_vec();
        child.push(b'/');
        child.extend_from_slice(&entry.name);
        let child_display = format!("{dir_display}/{}", display_name(&entry.name));
        match entry.kind {
            EntryKind::Dir => walk_files(source, &child, &child_display, depth + 1, out)?,
            EntryKind::File => {
                let lower = child_display.to_ascii_lowercase();
                if lower.ends_with(".txt") {
                    out.push((child_display, child));
                }
            }
        }
    }
    Ok(())
}

pub(super) fn display_name(bytes: &[u8]) -> String {
    yu_format::Codec::Cp932
        .decode_lossy(bytes)
        .0
        .into_iter()
        .collect()
}

pub fn split_leading_command(line: &str) -> (Option<String>, Option<String>) {
    let mut chars: Vec<char> = line.chars().collect();
    let mut command = None;
    loop {
        let trimmed: String = chars.iter().skip_while(|c| c.is_whitespace()).collect();
        if !trimmed.starts_with('\u{5C}') {
            let text = trimmed.trim().to_string();
            return (command, (!text.is_empty()).then_some(text));
        }
        let Some((name, end)) = leading_command_end(&trimmed) else {
            return (command, None);
        };
        if command.is_none() {
            command = Some(name);
        }
        chars = trimmed.chars().skip(end).collect();
        if chars.iter().all(|c| c.is_whitespace()) {
            return (command, None);
        }
    }
}

pub(super) fn leading_command_end(line: &str) -> Option<(String, usize)> {
    let chars: Vec<char> = line.chars().collect();
    if chars.first() != Some(&'\u{5C}') {
        return None;
    }
    let mut i = 1usize;
    let mut name = String::new();
    while i < chars.len()
        && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '.')
    {
        name.push(chars[i]);
        i += 1;
    }
    if name.is_empty() {
        return None;
    }
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    if chars.get(i) != Some(&'(') {
        return Some((name, i));
    }
    let mut depth = 0i32;
    let mut in_string = false;
    let mut j = i;
    while j < chars.len() {
        let c = chars[j];
        if in_string {
            match c {
                '\u{5C}' => {
                    j += 2;
                    continue;
                }
                '"' => in_string = false,
                _ => {}
            }
            j += 1;
            continue;
        }
        match c {
            '"' => in_string = true,
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some((name, j + 1));
                }
            }
            _ => {}
        }
        j += 1;
    }
    Some((name, chars.len()))
}

pub fn clean_line(line: &str, in_block: &mut bool) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    let mut in_string = false;
    while i < chars.len() {
        let c = chars[i];
        if *in_block {
            if c == '*' && chars.get(i + 1) == Some(&'/') {
                *in_block = false;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if in_string {
            out.push(c);
            if c == '\\' {
                if let Some(next) = chars.get(i + 1) {
                    out.push(*next);
                }
                i += 2;
                continue;
            }
            if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'*') {
            *in_block = true;
            i += 2;
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            break;
        }
        if c == '"' {
            in_string = true;
        }
        out.push(c);
        i += 1;
    }
    out
}
