//! Reader for `reverse/evidence/*.flat.tsv` (reverse/scripts/flatten_evidence.py): one `path<TAB>value`
//! row per leaf, values in compact JSON. Tests pass the file itself through `include_str!` so the
//! Rust expectation is the evidence file (RE-GOAL.md phase Ⅰ).

pub(crate) fn rows(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let (path, value) = line.split_once('\t').expect("path<TAB>value");
            (path.to_string(), value.to_string())
        })
        .collect()
}

pub(crate) fn get<'a>(rows: &'a [(String, String)], path: &str) -> &'a str {
    rows.iter()
        .find(|(p, _)| p == path)
        .unwrap_or_else(|| panic!("missing evidence path {path}"))
        .1
        .as_str()
}

/// Indices `i` for which `prefix.i.` exists, in first-seen order.
pub(crate) fn children(rows: &[(String, String)], prefix: &str) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    let head = format!("{prefix}.");
    for (path, _) in rows {
        if let Some(rest) = path.strip_prefix(&head) {
            if let Some((index, tail)) = rest.split_once('.') {
                if !tail.is_empty() {
                    if let Ok(index) = index.parse::<usize>() {
                        if out.last() != Some(&index) {
                            out.push(index);
                        }
                    }
                }
            }
        }
    }
    out
}

/// Every integer of a (possibly nested) JSON array of integers, in order — `[[0,0,0,64,1,7]]`
/// flattens like a flat `[...]` (a nested leaf is a list of rows with fixed-width records).
pub(crate) fn ints(value: &str) -> Vec<i64> {
    let inner: String = value
        .chars()
        .filter(|c| !matches!(c, '[' | ']' | ' '))
        .collect();
    if inner.is_empty() {
        return Vec::new();
    }
    inner
        .split(',')
        .map(|v| v.trim().parse().expect("integer"))
        .collect()
}

/// Every integer token of a (possibly nested) JSON array, in order, as bytes — pixel rows such
/// as `[[20,40,60,255],[...]]`.
pub(crate) fn nested_u8(value: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut token = String::new();
    for ch in value.chars() {
        if ch.is_ascii_digit() || ch == '-' {
            token.push(ch);
        } else if !token.is_empty() {
            out.push(token.parse().expect("byte"));
            token.clear();
        }
    }
    if !token.is_empty() {
        out.push(token.parse().expect("byte"));
    }
    out
}

pub(crate) fn floats(value: &str) -> Vec<f64> {
    let inner = value.trim().trim_start_matches('[').trim_end_matches(']');
    if inner.trim().is_empty() {
        return Vec::new();
    }
    inner
        .split(',')
        .map(|v| v.trim().parse().expect("float"))
        .collect()
}

pub(crate) fn float(value: &str) -> f64 {
    value.trim().parse().expect("float")
}

pub(crate) fn int(value: &str) -> i64 {
    value.trim().parse().expect("integer")
}
