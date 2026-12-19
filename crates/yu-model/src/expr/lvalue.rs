use crate::expr::IndexExpr;
use crate::expr::RawInstr;
use crate::expr::instr::read_i64;
use crate::expr::instr::var_of;
use crate::value::VarRef;

#[derive(Clone, Debug, PartialEq)]
pub struct LValuePlan {
    pub var: VarRef,
    pub indices: Vec<IndexExpr>,
}

#[must_use]
pub fn lvalue_plan(instrs: &[RawInstr]) -> Option<LValuePlan> {
    let (first, rest) = instrs.split_first()?;
    if !matches!(first.op, 0x56 | 0x76) {
        return None;
    }
    let var = var_of(first)?;

    let body = match rest.last() {
        Some(last) if last.op == 0x29 => &rest[..rest.len() - 1],
        _ => rest,
    };
    let mut stack: Vec<IndexExpr> = Vec::new();
    for ins in body {
        match ins.op {
            0x2c => {}
            0x42 if ins.payload.len() == 1 => {
                stack.push(IndexExpr::Const(i64::from(ins.payload[0] as i8)));
            }
            0x57 if ins.payload.len() == 2 => {
                stack.push(IndexExpr::Const(i64::from(i16::from_le_bytes([
                    ins.payload[0],
                    ins.payload[1],
                ]))));
            }
            0x49 if ins.payload.len() == 4 => {
                stack.push(IndexExpr::Const(i64::from(i32::from_le_bytes([
                    ins.payload[0],
                    ins.payload[1],
                    ins.payload[2],
                    ins.payload[3],
                ]))));
            }
            0x4c if ins.payload.len() == 8 => {
                stack.push(IndexExpr::Const(read_i64(&ins.payload).ok()?));
            }
            0x48 => stack.push(IndexExpr::Var(var_of(ins)?)),

            0x21 | 0x25 | 0x26 | 0x2a | 0x2b | 0x2d | 0x2f | 0x3c | 0x3d | 0x3e | 0x41 | 0x4f | 0x53 | 0x5a | 0x5e
            | 0x7c => {
                let rhs = stack.pop()?;
                let lhs = stack.pop()?;
                stack.push(fold_index_binop(ins.op, lhs, rhs)?);
            }

            _ => return None,
        }
    }
    Some(LValuePlan { var, indices: stack })
}

pub(super) fn fold_index_binop(op: u8, lhs: IndexExpr, rhs: IndexExpr) -> Option<IndexExpr> {
    match (lhs, rhs) {
        (IndexExpr::Const(a), IndexExpr::Const(b)) => {
            let value = match op {
                0x2b => a.wrapping_add(b),
                0x2d => a.wrapping_sub(b),
                0x2a => a.wrapping_mul(b),
                0x41 => a & b,
                0x4f => a | b,
                0x5e => a ^ b,
                _ => return None,
            };
            Some(IndexExpr::Const(value))
        }
        (IndexExpr::Var(var), IndexExpr::Const(value)) => {
            matches!(op, 0x2b | 0x2d | 0x2a | 0x41 | 0x4f | 0x5e).then_some(IndexExpr::VarOpConst { var, op, value })
        }

        (IndexExpr::Const(value), IndexExpr::Var(var)) if matches!(op, 0x2b | 0x2a | 0x41 | 0x4f | 0x5e) => {
            Some(IndexExpr::VarOpConst { var, op, value })
        }
        _ => None,
    }
}
