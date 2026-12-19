use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::value::Value;

use crate::vm::Cmd;

pub(crate) fn str_less_ci(a: &[u8], b: &[u8]) -> bool {
    a.iter()
        .map(u8::to_ascii_lowercase)
        .cmp(b.iter().map(u8::to_ascii_lowercase))
        .is_lt()
}

pub(crate) fn windows_error(cmd: &Cmd, detail: &str) -> yu_diag::Diag {
    diag::fatal(
        code::rt::CMD_WINDOWS,
        Boundary::Script,
        format!("{}: {detail} (actually got {} windows)", cmd.name, cmd.windows.len()),
    )
}

pub fn str_char_count_with(codec: yu_format::Codec, bytes: &[u8]) -> usize {
    let mut i = 0;
    let mut n = 0;
    while i < bytes.len() {
        i += codec.char_len_at(bytes, i);
        n += 1;
    }
    n
}

pub fn copy_chars(bytes: &[u8], pos: usize, len: usize, codec: yu_format::Codec) -> Vec<u8> {
    let n = str_char_count_with(codec, bytes);
    let start = pos.saturating_sub(1).min(n);
    slice_chars_with(codec, bytes, start, start + len)
}

pub fn cut_chars(bytes: &[u8], pos: usize, len: usize, codec: yu_format::Codec) -> Vec<u8> {
    let n = str_char_count_with(codec, bytes);
    let start = pos.saturating_sub(1).min(n);
    let end = (start + len).min(n);
    let mut out = slice_chars_with(codec, bytes, 0, start);
    out.extend_from_slice(&slice_chars_with(codec, bytes, end, n));
    out
}

pub(crate) fn slice_chars_with(codec: yu_format::Codec, bytes: &[u8], start: usize, end: usize) -> Vec<u8> {
    if start >= end {
        return Vec::new();
    }
    let mut spans = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let step = codec.char_len_at(bytes, i);
        spans.push((i, i + step));
        i += step;
    }
    let start = start.min(spans.len());
    let end = end.min(spans.len());
    if start >= end {
        return Vec::new();
    }
    bytes[spans[start].0..spans[end - 1].1].to_vec()
}

pub fn ascii_case(bytes: &[u8], upper: bool, codec: yu_format::Codec) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let step = codec.char_len_at(bytes, i);
        if step == 2 {
            out.extend_from_slice(&bytes[i..i + step]);
            i += step;
            continue;
        }
        out.push(if upper {
            bytes[i].to_ascii_uppercase()
        } else {
            bytes[i].to_ascii_lowercase()
        });
        i += 1;
    }
    out
}

pub fn fullwidth_case(bytes: &[u8], upper: bool, codec: yu_format::Codec) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if codec == yu_format::Codec::Cp932 && i + 1 < bytes.len() && bytes[i] == 0x82 {
            let t = bytes[i + 1];
            let mapped = if upper && (0x81..=0x9a).contains(&t) {
                Some(0x82u8)
            } else if !upper && (0x60..=0x79).contains(&t) {
                Some(0x81u8)
            } else {
                None
            };
            if let Some(marker) = mapped {
                let tt = if marker == 0x82 {
                    0x60 + (t - 0x81)
                } else {
                    0x81 + (t - 0x60)
                };
                out.push(0x82);
                out.push(tt);
                i += 2;
                continue;
            }
        }
        let step = codec.char_len_at(bytes, i);
        if step == 2 {
            out.extend_from_slice(&bytes[i..i + step]);
            i += step;
            continue;
        }
        let b = bytes[i];
        out.push(if upper {
            b.to_ascii_uppercase()
        } else {
            b.to_ascii_lowercase()
        });
        i += 1;
    }
    out
}

pub(crate) fn into_str_bytes(v: Value) -> Result<Vec<u8>, yu_diag::Diag> {
    match v {
        Value::Str(bytes) => Ok(bytes),
        other => match other.cast_to_str()? {
            Value::Str(bytes) => Ok(bytes),
            _ => Ok(Vec::new()),
        },
    }
}

pub(crate) fn cp932_lossy(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    let mut s = String::with_capacity(bytes.len());
    for &b in bytes {
        if (0x20..0x7f).contains(&b) {
            s.push(b as char);
        } else {
            let _ = write!(s, "\\x{b:02x}");
        }
    }
    s
}
