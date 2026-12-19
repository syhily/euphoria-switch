use yu_diag::Boundary;

use crate::code;
use crate::diag;
use crate::expr::RawInstr;
use crate::expr::Slot;
use crate::value::Value;
use crate::value::VarRef;

pub trait VarAccess {
    fn read(&mut self, var: VarRef, indices: &[i64]) -> Result<Value, yu_diag::Diag>;

    fn read_scalar_int(&mut self, var: VarRef) -> Result<Option<i64>, yu_diag::Diag> {
        Ok(self.read(var, &[])?.as_int())
    }
}

pub(super) fn underflow(ins: &RawInstr) -> yu_diag::Diag {
    diag::fatal(
        code::rt::EXPR_MALFORMED,
        Boundary::Script,
        format!("not enough operands: op={:#04x} offset {}", ins.op, ins.offset),
    )
}

pub(super) fn pop_val<A: VarAccess + ?Sized>(
    stack: &mut Vec<Slot>,
    ins: &RawInstr,
    access: &mut A,
) -> Result<Value, yu_diag::Diag> {
    match stack.pop() {
        Some(Slot::Val(v)) => Ok(v),
        Some(Slot::Ref(r)) => access.read(r, &[]),
        None => Err(underflow(ins)),
    }
}

pub(super) fn int_of(v: &Value) -> Option<i64> {
    match v {
        Value::Int(i) => Some(*i),
        Value::Float(f) => Some(crate::value::trunc_f64_to_i64(*f)),
        Value::Str(_) => None,
    }
}

pub(super) fn binary_int(op: u8, lhs: &Value, rhs: &Value) -> Result<Value, yu_diag::Diag> {
    let (Some(a), Some(b)) = (int_of(lhs), int_of(rhs)) else {
        return binary(op, lhs, rhs);
    };
    Ok(match op {
        0x2a => Value::Int(a.wrapping_mul(b)),
        0x2b => Value::Int(a.wrapping_add(b)),
        0x2d => Value::Int(a.wrapping_sub(b)),
        0x2f => Value::Int(if b == 0 { 0 } else { a.wrapping_div(b) }),
        0x25 => Value::Int(if b == 0 { 0 } else { a.wrapping_rem(b) }),
        0x41 => Value::Int(a & b),
        0x4f => Value::Int(a | b),
        0x5e => Value::Int(a ^ b),
        0x21 => Value::Int((a != b) as i64),
        0x3d => Value::Int((a == b) as i64),
        0x3c => Value::Int((a < b) as i64),
        0x3e => Value::Int((a > b) as i64),
        0x53 => Value::Int((a <= b) as i64),
        0x5a => Value::Int((a >= b) as i64),
        0x26 => Value::Int(((a != 0) && (b != 0)) as i64),
        0x7c => Value::Int(((a != 0) || (b != 0)) as i64),
        _ => unreachable!("binary_int() call sites already constrain the opcode"),
    })
}

pub fn binary(op: u8, lhs: &Value, rhs: &Value) -> Result<Value, yu_diag::Diag> {
    match op {
        0x21 => Ok(Value::Int(lhs.ne(rhs)? as i64)),
        0x25 => lhs.rem(rhs),
        0x26 => lhs.logand(rhs),
        0x2a => lhs.mul(rhs),
        0x2b => lhs.add(rhs),
        0x2d => lhs.sub(rhs),
        0x2f => lhs.div(rhs),
        0x3c => Ok(Value::Int(lhs.lt(rhs)? as i64)),
        0x3d => Ok(Value::Int(lhs.eq(rhs)? as i64)),
        0x3e => Ok(Value::Int(lhs.gt(rhs)? as i64)),
        0x41 => lhs.bitand(rhs),
        0x4f => lhs.bitor(rhs),
        0x53 => Ok(Value::Int(lhs.le(rhs)? as i64)),
        0x5a => Ok(Value::Int(lhs.ge(rhs)? as i64)),
        0x5e => lhs.bitxor(rhs),
        0x7c => lhs.logor(rhs),
        _ => unreachable!("binary() call sites already constrain the opcode"),
    }
}
