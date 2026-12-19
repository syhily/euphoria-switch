use crate::expr::RawInstr;
use crate::expr::SimpleExpr;
use crate::expr::instr::read_i64;
use crate::expr::instr::var_of;

#[must_use]
pub fn simple_expr(instrs: &[RawInstr]) -> Option<SimpleExpr> {
    match instrs {
        [one] => match int_const(one) {
            Some(value) => Some(SimpleExpr::Const(value)),
            None if one.op == 0x48 => Some(SimpleExpr::Var(var_of(one)?)),
            None => None,
        },
        [first, second, op] if is_simple_binop(op.op) => {
            let lhs = match int_const(first) {
                Some(value) => SimpleExpr::Const(value),
                None if first.op == 0x48 => SimpleExpr::Var(var_of(first)?),
                None => return None,
            };
            let rhs = match int_const(second) {
                Some(value) => SimpleExpr::Const(value),
                None if second.op == 0x48 => SimpleExpr::Var(var_of(second)?),
                None => return None,
            };
            fold_simple(op.op, lhs, rhs)
        }
        _ => None,
    }
}

pub(super) fn fold_simple(op: u8, lhs: SimpleExpr, rhs: SimpleExpr) -> Option<SimpleExpr> {
    match (lhs, rhs) {
        (SimpleExpr::Const(a), SimpleExpr::Const(b)) => Some(SimpleExpr::Const(fold_int_pair(op, a, b)?)),
        (SimpleExpr::Var(var), SimpleExpr::Const(value)) => Some(SimpleExpr::VarOpConst { var, op, value }),
        (SimpleExpr::Const(value), SimpleExpr::Var(var)) => {
            if is_commutative(op) {
                Some(SimpleExpr::VarOpConst { var, op, value })
            } else {
                Some(SimpleExpr::ConstOpVar { value, op, var })
            }
        }
        (SimpleExpr::Var(lhs), SimpleExpr::Var(rhs)) => Some(SimpleExpr::VarOpVar { lhs, op, rhs }),
        _ => None,
    }
}

pub(super) fn is_simple_binop(op: u8) -> bool {
    matches!(
        op,
        0x21 | 0x25 | 0x26 | 0x2a | 0x2b | 0x2d | 0x2f | 0x3c | 0x3d | 0x3e | 0x41 | 0x4f | 0x53 | 0x5a | 0x5e | 0x7c
    )
}

pub(super) fn is_commutative(op: u8) -> bool {
    matches!(op, 0x2b | 0x2a | 0x26 | 0x41 | 0x4f | 0x5e | 0x21 | 0x3d | 0x7c)
}

pub(super) fn fold_int_pair(op: u8, a: i64, b: i64) -> Option<i64> {
    Some(match op {
        0x2b => a.wrapping_add(b),
        0x2d => a.wrapping_sub(b),
        0x2a => a.wrapping_mul(b),
        0x26 => i64::from((a != 0) && (b != 0)),
        0x41 => a & b,
        0x4f => a | b,
        0x5e => a ^ b,
        0x21 => i64::from(a != b),
        0x3d => i64::from(a == b),
        0x3c => i64::from(a < b),
        0x3e => i64::from(a > b),
        0x53 => i64::from(a <= b),
        0x5a => i64::from(a >= b),
        0x7c => i64::from((a != 0) || (b != 0)),

        _ => return None,
    })
}

pub(super) fn int_const(ins: &RawInstr) -> Option<i64> {
    match ins.op {
        0x42 if ins.payload.len() == 1 => Some(i64::from(ins.payload[0] as i8)),
        0x57 if ins.payload.len() == 2 => Some(i64::from(i16::from_le_bytes([ins.payload[0], ins.payload[1]]))),
        0x49 if ins.payload.len() == 4 => Some(i64::from(i32::from_le_bytes([
            ins.payload[0],
            ins.payload[1],
            ins.payload[2],
            ins.payload[3],
        ]))),
        0x4c if ins.payload.len() == 8 => read_i64(&ins.payload).ok(),
        _ => None,
    }
}
