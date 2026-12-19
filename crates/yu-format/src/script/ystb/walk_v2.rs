use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::script::yscm::CommandTable;
use crate::script::ystb::V2Inst;
use crate::script::ystb::checked_at;
use crate::script::ystb::key_suspect;
use crate::script::ystb::limit;
use crate::script::ystb::returncode_op;

pub(super) fn walk_v2(
    code: &[u8],
    version: u32,
    table: &CommandTable,
    expr_size: usize,
    origin: &[u8],
) -> Result<Vec<V2Inst>, Diag> {
    let rc = returncode_op(table, origin)?;
    let mut out = Vec::new();
    let mut at = 0usize;
    while at < code.len() {
        let head = u32::try_from(at).unwrap_or(u32::MAX);
        if code.len() - at < 6 {
            return Err(Diag::fatal(code::TRUNCATED, Boundary::Format)
                .at_data(origin, at as u64)
                .with_detail(format!(
                    "V2 instruction header truncated: offset {at}, {} bytes left",
                    code.len() - at
                )));
        }
        let op = code[at];
        let argc = code[at + 1];
        let line = u32::from_le_bytes([code[at + 2], code[at + 3], code[at + 4], code[at + 5]]);
        if usize::from(op) >= table.commands.len() {
            return Err(Diag::fatal(code::YBN_OPCODE, Boundary::Format)
                .at_data(origin, head as u64)
                .with_detail(format!(
                    "V2 instruction ordinal {op} exceeds the ysc table ({} entries)",
                    table.commands.len()
                )));
        }
        at += 6;
        if op == rc {
            let width = if version == 290 { 8 } else { 4 };
            let end = checked_at(at, width, origin)?;
            if end > code.len() {
                return Err(Diag::fatal(code::TRUNCATED, Boundary::Format)
                    .at_data(origin, at as u64)
                    .with_detail(format!(
                        "V2 RETURNCODE payload truncated: offset {at} needs {width} bytes, {} left",
                        code.len() - at
                    )));
            }
            out.push(V2Inst {
                head,
                op,
                argc,
                line,
                args_at: at,
                args_len: width,
            });
            at = end;
            continue;
        }
        let need = usize::from(argc)
            .checked_mul(12)
            .ok_or_else(|| limit(origin, at as u64, "V2 argc × 12"))?;
        let end = checked_at(at, need, origin)?;
        if end > code.len() {
            return Err(Diag::fatal(code::TRUNCATED, Boundary::Format)
                .at_data(origin, at as u64)
                .with_detail(format!(
                    "V2 argument window truncated: instruction offset {head}, argc {argc}, {} bytes left",
                    code.len() - at
                )));
        }
        for slot in 0..usize::from(argc) {
            let w = at + slot * 12;
            let typ = code[w + 2];
            let size = u32::from_le_bytes([code[w + 4], code[w + 5], code[w + 6], code[w + 7]]) as usize;
            let offset = u32::from_le_bytes([code[w + 8], code[w + 9], code[w + 10], code[w + 11]]) as usize;
            if typ != 0 && size > 0 {
                let fits = offset.checked_add(size).is_some_and(|v| v <= expr_size);
                if !fits {
                    return Err(key_suspect(
                        origin,
                        format!(
                            "V2 window (instruction offset {head}, slot {slot}) offset {offset} + size {size} \
                             exceeds expr section {expr_size} bytes"
                        ),
                    ));
                }
            }
        }
        out.push(V2Inst {
            head,
            op,
            argc,
            line,
            args_at: at,
            args_len: 0,
        });
        at = end;
    }
    Ok(out)
}
