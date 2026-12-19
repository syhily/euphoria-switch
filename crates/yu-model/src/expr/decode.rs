use yu_diag::Boundary;

use crate::code;
use crate::diag;
use crate::expr::RawInstr;
use crate::expr::instr::scan_literal_term;
use crate::expr::instr::split_record;
pub fn decode_pooled(window: &[u8], out: &mut Vec<RawInstr>) -> Result<(), yu_diag::Diag> {
    out.clear();
    let mut p = 0usize;
    while p < window.len() {
        let (next, ins) = split_record(window, p)?;
        out.push(ins);
        p = next;
    }
    Ok(())
}

pub fn decode(window: &[u8]) -> Result<Vec<RawInstr>, yu_diag::Diag> {
    let mut out = Vec::new();
    let mut p = 0usize;
    while p < window.len() {
        let (next, ins) = split_record(window, p)?;
        out.push(ins);
        p = next;
    }
    Ok(out)
}

pub fn decode_self_delimited(window: &[u8], tail: &[u8], codec: yu_format::Codec) -> Option<(Vec<RawInstr>, usize)> {
    let limit = window.len() + tail.len();
    let mut out = Vec::new();
    let mut pos = 0usize;
    let mut consumed = window.len();
    while pos < window.len() {
        if pos + 3 > window.len() {
            return None;
        }
        let op = window[pos];
        let declared = u16::from_le_bytes([window[pos + 1], window[pos + 2]]) as usize;
        if op == 0x4d {
            let term = *window.get(pos + 3)?;
            let Some(declared_end) = pos.checked_add(3 + declared) else {
                return None;
            };

            if declared_end <= window.len()
                && scan_literal_term(window, tail, pos + 4, term, declared_end, codec).is_some()
            {
                out.push(RawInstr {
                    offset: pos,
                    op,
                    payload: window.get(pos + 3..declared_end)?.to_vec(),
                });
                pos = declared_end;
                continue;
            }

            let close = scan_literal_term(window, tail, pos + 4, term, limit, codec)?;
            let end = close + 1;
            let mut payload = Vec::with_capacity(end - pos - 3);
            for index in pos + 3..end {
                payload.push(if index < window.len() {
                    window[index]
                } else {
                    *tail.get(index - window.len())?
                });
            }
            out.push(RawInstr {
                offset: pos,
                op,
                payload,
            });
            pos = end;
            consumed = end.max(consumed);
            continue;
        }
        let Some(end) = pos.checked_add(3 + declared) else {
            return None;
        };
        if end > window.len() {
            return None;
        }
        out.push(RawInstr {
            offset: pos,
            op,
            payload: window[pos + 3..end].to_vec(),
        });
        pos = end;
    }
    Some((out, consumed))
}

pub fn decode_string_literal(payload: &[u8]) -> Result<Vec<u8>, yu_diag::Diag> {
    decode_string_literal_with(payload, yu_format::Codec::Cp932)
}

pub fn decode_string_literal_with(payload: &[u8], codec: yu_format::Codec) -> Result<Vec<u8>, yu_diag::Diag> {
    let (Some(&term), true) = (payload.first(), payload.len() >= 2) else {
        return Err(diag::fatal(
            code::rt::EXPR_MALFORMED,
            Boundary::Script,
            "string literal missing its delimiter",
        ));
    };
    let body = &payload[1..];
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < body.len() {
        let b = body[i];

        if b == term {
            return Ok(out);
        }
        if b == b'\\' {
            match body.get(i + 1) {
                None => {
                    return Err(diag::fatal(
                        code::rt::EXPR_MALFORMED,
                        Boundary::Script,
                        "string literal ends with a backslash",
                    ));
                }
                Some(x) if *x == term => {
                    if i + 1 == body.len() - 1 {
                        out.push(b);
                        i += 1;
                    } else {
                        out.push(*x);
                        i += 2;
                    }
                }
                Some(b'\\') => {
                    out.push(b'\\');
                    i += 2;
                }
                Some(b'n') => {
                    out.push(0x0a);
                    i += 2;
                }
                Some(b't') => {
                    out.push(0x09);
                    i += 2;
                }
                Some(other) => {
                    out.push(*other);
                    i += 2;
                }
            }
            continue;
        }
        if codec.is_lead(b) {
            if let Some(&next) = body.get(i + 1) {
                if codec.is_trail(next) {
                    out.push(b);
                    out.push(next);
                    i += 2;
                    continue;
                }
            }
        }
        out.push(b);
        i += 1;
    }
    Err(diag::fatal(
        code::rt::EXPR_MALFORMED,
        Boundary::Script,
        "string literal unterminated",
    ))
}
