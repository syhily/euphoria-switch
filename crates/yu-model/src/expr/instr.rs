use yu_diag::Boundary;

use crate::code;
use crate::diag;
use crate::expr::RawInstr;
use crate::expr::decode::decode_string_literal;
use crate::value::Value;
use crate::value::VarRef;
use crate::value::VarSpace;

pub(super) fn split_record(window: &[u8], p: usize) -> Result<(usize, RawInstr), yu_diag::Diag> {
    if p + 3 > window.len() {
        return Err(diag::fatal(
            code::rt::EXPR_MALFORMED,
            Boundary::Script,
            format!(
                "record header truncated: window offset {p}, {} bytes left",
                window.len() - p
            ),
        ));
    }
    let op = window[p];
    let len = u16::from_le_bytes([window[p + 1], window[p + 2]]) as usize;
    let end = p + 3 + len;
    if end > window.len() {
        let body = &window[p + 3..];
        let terminated = body.first().is_some_and(|&term| body[1..].contains(&term));
        if op != 0x4d || !terminated {
            return Err(diag::fatal(
                code::rt::EXPR_MALFORMED,
                Boundary::Script,
                format!(
                    "operand out of bounds: op={op:#04x} offset {p} declares {len} bytes, window has {}",
                    window.len()
                ),
            ));
        }
        return Ok((
            end,
            RawInstr {
                offset: p,
                op,
                payload: body.to_vec(),
            },
        ));
    }
    Ok((
        end,
        RawInstr {
            offset: p,
            op,
            payload: window[p + 3..end].to_vec(),
        },
    ))
}

pub fn window_literal_unclosed(window: &[u8], codec: yu_format::Codec) -> bool {
    let mut pos = 0usize;
    while pos + 3 <= window.len() {
        let op = window[pos];
        let declared = u16::from_le_bytes([window[pos + 1], window[pos + 2]]) as usize;
        let Some(end) = pos.checked_add(3 + declared) else {
            return true;
        };
        if op == 0x4d {
            let Some(&term) = window.get(pos + 3) else {
                return true;
            };
            if end > window.len() || declared < 2 {
                return true;
            }
            if scan_literal_term(window, &[], pos + 4, term, end, codec).is_none() {
                return true;
            }
        } else if end > window.len() {
            return true;
        }
        pos = end;
    }
    false
}

pub fn scan_literal_term(
    window: &[u8],
    tail: &[u8],
    start: usize,
    term: u8,
    limit: usize,
    codec: yu_format::Codec,
) -> Option<usize> {
    let mut index = start;
    while index < limit {
        let byte = if index < window.len() {
            window[index]
        } else {
            *tail.get(index - window.len())?
        };
        if byte == term {
            return Some(index);
        }
        if byte == b'\\' {
            let next = if index + 1 < window.len() {
                Some(window[index + 1])
            } else {
                tail.get(index + 1 - window.len()).copied()
            };
            if next == Some(term) && index + 1 + 1 != limit {
                index += 2;
                continue;
            }
            index += 1;
            continue;
        }
        if codec.is_lead(byte) {
            let next = if index + 1 < window.len() {
                Some(window[index + 1])
            } else {
                tail.get(index + 1 - window.len()).copied()
            };
            if next.is_some_and(|trail| codec.is_trail(trail)) {
                let width = codec.next_char(window, index).map_or(2, |(_, width)| width).max(2);
                index += width;
                continue;
            }
        }
        index += 1;
    }
    None
}

pub(super) fn malformed(ins: &RawInstr, what: &str) -> yu_diag::Diag {
    diag::fatal(
        code::rt::EXPR_MALFORMED,
        Boundary::Script,
        format!("{what} (op={:#04x} offset {})", ins.op, ins.offset),
    )
}

pub(super) fn read_i64(payload: &[u8]) -> Result<i64, yu_diag::Diag> {
    let b: [u8; 8] = payload.get(..8).and_then(|s| s.try_into().ok()).ok_or_else(|| {
        diag::fatal(
            code::rt::EXPR_MALFORMED,
            Boundary::Script,
            format!("8-byte immediate payload length mismatch: {}", payload.len()),
        )
    })?;
    Ok(i64::from_le_bytes(b))
}

pub fn single_var(instrs: &[RawInstr]) -> Option<VarRef> {
    let [ins] = instrs else { return None };
    if !matches!(ins.op, 0x48 | 0x56 | 0x76) {
        return None;
    }
    var_of(ins)
}

pub fn single_value_var(instrs: &[RawInstr]) -> Option<VarRef> {
    let [ins] = instrs else { return None };
    if ins.op != 0x48 {
        return None;
    }
    var_of(ins)
}

pub(super) fn var_of(ins: &RawInstr) -> Option<VarRef> {
    if ins.payload.len() != 3 {
        return None;
    }
    Some(VarRef {
        space: VarSpace::from_prefix(ins.payload[0]),
        id: u16::from_le_bytes([ins.payload[1], ins.payload[2]]),
    })
}

pub fn instr_supported(ins: &RawInstr) -> bool {
    match ins.op {
        0x42 => ins.payload.len() == 1,
        0x57 => ins.payload.len() == 2,
        0x49 => ins.payload.len() == 4,
        0x4c | 0x46 => ins.payload.len() == 8,
        0x4d => decode_string_literal(&ins.payload).is_ok(),
        0x48 | 0x56 | 0x76 => ins.payload.len() == 3,
        _ => matches!(
            ins.op,
            0x29 | 0x2c
                | 0x21
                | 0x25
                | 0x26
                | 0x2a
                | 0x2b
                | 0x2d
                | 0x2f
                | 0x3c
                | 0x3d
                | 0x3e
                | 0x41
                | 0x4f
                | 0x53
                | 0x5a
                | 0x5e
                | 0x7c
                | 0x52
                | 0x69
                | 0x73
        ),
    }
}

pub fn const_value_instrs(instrs: &[RawInstr]) -> Option<Value> {
    let [ins] = instrs else { return None };
    let bytes = &ins.payload;
    match ins.op {
        0x42 if bytes.len() == 1 => Some(Value::Int(i64::from(bytes[0] as i8))),
        0x57 if bytes.len() == 2 => Some(Value::Int(i64::from(i16::from_le_bytes([bytes[0], bytes[1]])))),
        0x49 if bytes.len() == 4 => Some(Value::Int(i64::from(i32::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3],
        ])))),
        0x4c if bytes.len() == 8 => Some(Value::Int(i64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]))),
        0x46 if bytes.len() == 8 => Some(Value::Float(f64::from_bits(u64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ])))),
        0x4d => decode_string_literal(bytes).ok().map(Value::Str),
        _ => None,
    }
}
