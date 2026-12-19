use yu_model::value::ElemType;
use yu_model::value::Value;
use yu_model::value::VarRef;

use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;

pub(crate) fn array_needle(
    varinfo_names: &[String],
    vm: &mut Vm,
    cmd: &Cmd,
    st: &ExecState,
    set: VarRef,
) -> Result<Option<Value>, VmError> {
    let ty = vm.store.shape(set).map(|s| s.0);
    let want = match ty {
        Some(ElemType::Str) => "STR",
        Some(ElemType::Float) => "FLT",
        Some(ElemType::Int) => "INT",
        None => return Ok(None),
    };
    let Some(slot) = varinfo_names.iter().position(|n| n == want).map(|i| i as u8) else {
        return Ok(None);
    };
    for w in &cmd.windows {
        if w.rec.length == 0 || w.rec.kind != slot {
            continue;
        }
        return Ok(Some(vm.eval_window(st, w)?));
    }
    let _ = cmd;
    Ok(None)
}

pub(crate) fn flat_indices(dims: &[usize], flat: usize) -> Vec<i64> {
    if dims.is_empty() {
        return Vec::new();
    }
    let mut idx = vec![0i64; dims.len()];
    let mut rest = flat;
    for k in (0..dims.len()).rev() {
        let dim = dims[k].max(1);
        idx[k] = (rest % dim) as i64;
        rest /= dim;
    }
    idx
}

pub fn parse_csv_cells(bytes: &[u8], codec: yu_format::Codec) -> Vec<Vec<u8>> {
    parse_csv_cells_lined(bytes, codec)
        .into_iter()
        .map(|(_, cell)| cell)
        .collect()
}

pub fn parse_csv_cells_lined(bytes: &[u8], codec: yu_format::Codec) -> Vec<(u32, Vec<u8>)> {
    let mut buf = Vec::with_capacity(bytes.len() + 2);
    buf.extend_from_slice(bytes);
    buf.extend_from_slice(b"\r\n");
    let mut cells = Vec::new();
    let mut pos = 0usize;
    let mut field_start = 0usize;
    let mut in_double = false;
    let mut in_single = false;
    let mut seen_nonspace = false;
    let mut empty = true;
    let mut saw_comma = false;
    let mut line = 1u32;
    while pos < buf.len() {
        let ch = buf[pos];
        if ch == b',' && !in_double && !in_single {
            cells.push((line, buf[field_start..pos].to_vec()));
            pos += 1;
            field_start = pos;
            seen_nonspace = false;
            empty = false;
            saw_comma = true;
            continue;
        }
        if ch == b'\r' || ch == b'\n' {
            let advance = if ch == b'\r' && buf.get(pos + 1) == Some(&b'\n') {
                2
            } else {
                1
            };
            if saw_comma {
                cells.push((line, buf[field_start..pos].to_vec()));
            } else if empty {
                cells.push((line, Vec::new()));
            }
            pos += advance;
            field_start = pos;
            in_double = false;

            seen_nonspace = false;
            empty = true;
            saw_comma = false;
            line += 1;
            continue;
        }
        if ch == b'"' {
            in_double = !in_double;
            pos += 1;
            continue;
        }
        if ch == b'\'' {
            in_single = !in_single;
            pos += 1;
            continue;
        }
        if !in_double && !in_single && !seen_nonspace && (ch == b' ' || ch == b'\t') {
            pos += 1;
            field_start = pos;
            continue;
        }
        pos += codec.char_len_at(&buf, pos);
        seen_nonspace = true;
        empty = false;
    }
    cells
}

pub fn csv_line_count_0466(bytes: &[u8]) -> usize {
    let mut lines = 1usize;
    let mut pos = 0usize;
    while pos < bytes.len() {
        match bytes[pos] {
            b'\r' => {
                pos += if bytes.get(pos + 1) == Some(&b'\n') { 2 } else { 1 };
                lines += 1;
            }
            b'\n' => {
                pos += 1;
                lines += 1;
            }
            _ => pos += 1,
        }
    }
    lines
}
