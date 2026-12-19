use crate::export::scenarios::clean_line;
use crate::export::scenarios::literals::decode_text;
use crate::export::scenarios::split_leading_command;
#[allow(unused_assignments)]
pub(crate) fn extract_scenario_lines(
    bytes: &[u8],
    codec: yu_format::Codec,
    tunnel: Option<&yu_format::text::TunnelTable>,
    file: &str,
    warnings: &mut Vec<String>,
) -> Vec<(u32, u32, String, String, String, String, String)> {
    let mut out = Vec::new();
    let mut in_block = false;
    let mut scene = String::new();
    let mut line_no = 0u32;
    let mut label = String::new();
    for raw in bytes.split(|b| *b == b'\n') {
        line_no += 1;
        let mut line_seq = 0u32;
        let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
        let (line, invalid) = decode_text(codec, tunnel, raw);
        let cleaned = clean_line(&line, &mut in_block);
        if let Some(rest) = cleaned.trim_start().strip_prefix('#') {
            let name = rest.trim().to_string();
            if scene.is_empty() {
                scene = name.clone();
            }
            label = name;
        }
        let mut line_units = 0usize;
        for (macro_name, text) in extract_macros(&cleaned) {
            let upper = macro_name.to_ascii_uppercase();
            if !(upper.starts_with('L') && upper.len() <= 3) {
                continue;
            }
            out.push((
                line_no,
                line_seq,
                scene.clone(),
                label.clone(),
                "macro".to_string(),
                upper,
                text,
            ));
            line_seq += 1;
            line_units += 1;
        }
        if line_units == 0 {
            let trimmed = cleaned.trim();
            if !trimmed.is_empty() && !trimmed.starts_with('#') {
                let (command, text) = split_leading_command(trimmed);
                if let Some(text) = text {
                    out.push((
                        line_no,
                        line_seq,
                        scene.clone(),
                        label.clone(),
                        "text".to_string(),
                        command.unwrap_or_else(|| "-".to_string()),
                        text,
                    ));
                    line_seq += 1;
                    line_units += 1;
                }
            }
        }
        if line_units > 0 && invalid > 0 {
            warnings.push(format!(
                "{file} line {line_no}: {} bytes failed to decode under {} (the line contains dialogue)",
                invalid,
                codec.as_str()
            ));
        }
    }
    out
}

pub fn extract_macros(line: &str) -> Vec<(String, String)> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] != '\\' {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        let mut name = String::new();
        while j < chars.len() && chars[j].is_ascii_alphabetic() && name.len() < 8 {
            name.push(chars[j]);
            j += 1;
        }
        let mut k = j;
        while k < chars.len() && chars[k].is_whitespace() {
            k += 1;
        }
        if !name.is_empty() && chars.get(k) == Some(&'(') {
            let mut m = k + 1;
            while m < chars.len() && chars[m].is_whitespace() {
                m += 1;
            }
            if chars.get(m) == Some(&'"') {
                let mut text = String::new();
                let mut n = m + 1;
                let mut closed = false;
                while n < chars.len() {
                    let c = chars[n];
                    if c == '\\' {
                        match chars.get(n + 1) {
                            Some('"') => text.push('"'),
                            Some('\\') => text.push('\\'),
                            Some(other) => {
                                text.push('\\');
                                text.push(*other);
                            }
                            None => text.push('\\'),
                        }
                        n += 2;
                        continue;
                    }
                    if c == '"' {
                        closed = true;
                        n += 1;
                        break;
                    }
                    text.push(c);
                    n += 1;
                }
                if closed {
                    out.push((name, text));
                    i = n;
                    continue;
                }
            }
        }
        i = j.max(i + 1);
    }
    out
}
