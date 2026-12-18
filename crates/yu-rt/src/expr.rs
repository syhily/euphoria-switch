mod evaluator;
pub use evaluator::Evaluator;
mod decode;
pub use decode::{
    decode, decode_pooled, decode_self_delimited, decode_string_literal, decode_string_literal_with,
};

use yu_diag::Boundary;

use crate::value::{Value, VarRef, VarSpace};
use crate::{code, diag};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawInstr {
    pub offset: usize,
    pub op: u8,

    pub payload: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Slot {
    Val(Value),
    Ref(VarRef),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamTy {
    Int,
    Float,
    Str,

    Raw,
}

impl ParamTy {
    pub fn coerce(self, v: Value) -> Value {
        match self {
            ParamTy::Int => Value::Int(
                v.as_int()
                    .unwrap_or_else(|| crate::value::trunc_f64_to_i64(v.as_f64().unwrap_or(0.0))),
            ),

            ParamTy::Float => Value::Float(v.as_f64().unwrap_or(0.0)),
            ParamTy::Str => match v {
                Value::Str(_) => v,
                other => Value::Str(other.to_event_repr().into_bytes()),
            },
            ParamTy::Raw => v,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LValue {
    pub var: VarRef,

    pub indices: smallvec::SmallVec<[i64; 4]>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IndexExpr {
    Const(i64),
    Var(VarRef),

    VarOpConst { var: VarRef, op: u8, value: i64 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SimpleExpr {
    Const(i64),
    Var(VarRef),
    VarOpConst { var: VarRef, op: u8, value: i64 },
    ConstOpVar { value: i64, op: u8, var: VarRef },
    VarOpVar { lhs: VarRef, op: u8, rhs: VarRef },
}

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

fn fold_simple(op: u8, lhs: SimpleExpr, rhs: SimpleExpr) -> Option<SimpleExpr> {
    match (lhs, rhs) {
        (SimpleExpr::Const(a), SimpleExpr::Const(b)) => {
            Some(SimpleExpr::Const(fold_int_pair(op, a, b)?))
        }
        (SimpleExpr::Var(var), SimpleExpr::Const(value)) => {
            Some(SimpleExpr::VarOpConst { var, op, value })
        }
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

fn is_simple_binop(op: u8) -> bool {
    matches!(
        op,
        0x21 | 0x25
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
    )
}

fn is_commutative(op: u8) -> bool {
    matches!(
        op,
        0x2b | 0x2a | 0x26 | 0x41 | 0x4f | 0x5e | 0x21 | 0x3d | 0x7c
    )
}

fn fold_int_pair(op: u8, a: i64, b: i64) -> Option<i64> {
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

fn int_const(ins: &RawInstr) -> Option<i64> {
    match ins.op {
        0x42 if ins.payload.len() == 1 => Some(i64::from(ins.payload[0] as i8)),
        0x57 if ins.payload.len() == 2 => Some(i64::from(i16::from_le_bytes([
            ins.payload[0],
            ins.payload[1],
        ]))),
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

            0x21 | 0x25 | 0x26 | 0x2a | 0x2b | 0x2d | 0x2f | 0x3c | 0x3d | 0x3e | 0x41 | 0x4f
            | 0x53 | 0x5a | 0x5e | 0x7c => {
                let rhs = stack.pop()?;
                let lhs = stack.pop()?;
                stack.push(fold_index_binop(ins.op, lhs, rhs)?);
            }

            _ => return None,
        }
    }
    Some(LValuePlan {
        var,
        indices: stack,
    })
}

fn fold_index_binop(op: u8, lhs: IndexExpr, rhs: IndexExpr) -> Option<IndexExpr> {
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
            matches!(op, 0x2b | 0x2d | 0x2a | 0x41 | 0x4f | 0x5e).then_some(IndexExpr::VarOpConst {
                var,
                op,
                value,
            })
        }

        (IndexExpr::Const(value), IndexExpr::Var(var))
            if matches!(op, 0x2b | 0x2a | 0x41 | 0x4f | 0x5e) =>
        {
            Some(IndexExpr::VarOpConst { var, op, value })
        }
        _ => None,
    }
}

pub trait VarAccess {
    fn read(&mut self, var: VarRef, indices: &[i64]) -> Result<Value, yu_diag::Diag>;

    fn read_scalar_int(&mut self, var: VarRef) -> Result<Option<i64>, yu_diag::Diag> {
        Ok(self.read(var, &[])?.as_int())
    }
}

fn underflow(ins: &RawInstr) -> yu_diag::Diag {
    diag::fatal(
        code::rt::EXPR_MALFORMED,
        Boundary::Script,
        format!(
            "not enough operands: op={:#04x} offset {}",
            ins.op, ins.offset
        ),
    )
}

fn pop_val<A: VarAccess + ?Sized>(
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

fn int_of(v: &Value) -> Option<i64> {
    match v {
        Value::Int(i) => Some(*i),
        Value::Float(f) => Some(crate::value::trunc_f64_to_i64(*f)),
        Value::Str(_) => None,
    }
}

fn binary_int(op: u8, lhs: &Value, rhs: &Value) -> Result<Value, yu_diag::Diag> {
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

fn split_record(window: &[u8], p: usize) -> Result<(usize, RawInstr), yu_diag::Diag> {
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
                let width = codec
                    .next_char(window, index)
                    .map_or(2, |(_, width)| width)
                    .max(2);
                index += width;
                continue;
            }
        }
        index += 1;
    }
    None
}

fn malformed(ins: &RawInstr, what: &str) -> yu_diag::Diag {
    diag::fatal(
        code::rt::EXPR_MALFORMED,
        Boundary::Script,
        format!("{what} (op={:#04x} offset {})", ins.op, ins.offset),
    )
}

fn read_i64(payload: &[u8]) -> Result<i64, yu_diag::Diag> {
    let b: [u8; 8] = payload
        .get(..8)
        .and_then(|s| s.try_into().ok())
        .ok_or_else(|| {
            diag::fatal(
                code::rt::EXPR_MALFORMED,
                Boundary::Script,
                format!(
                    "8-byte immediate payload length mismatch: {}",
                    payload.len()
                ),
            )
        })?;
    Ok(i64::from_le_bytes(b))
}

pub(crate) fn single_var(instrs: &[RawInstr]) -> Option<VarRef> {
    let [ins] = instrs else { return None };
    if !matches!(ins.op, 0x48 | 0x56 | 0x76) {
        return None;
    }
    var_of(ins)
}

pub(crate) fn single_value_var(instrs: &[RawInstr]) -> Option<VarRef> {
    let [ins] = instrs else { return None };
    if ins.op != 0x48 {
        return None;
    }
    var_of(ins)
}

fn var_of(ins: &RawInstr) -> Option<VarRef> {
    if ins.payload.len() != 3 {
        return None;
    }
    Some(VarRef {
        space: VarSpace::from_prefix(ins.payload[0]),
        id: u16::from_le_bytes([ins.payload[1], ins.payload[2]]),
    })
}

pub(crate) fn instr_supported(ins: &RawInstr) -> bool {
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

pub(crate) fn const_value_instrs(instrs: &[RawInstr]) -> Option<Value> {
    let [ins] = instrs else { return None };
    let bytes = &ins.payload;
    match ins.op {
        0x42 if bytes.len() == 1 => Some(Value::Int(i64::from(bytes[0] as i8))),
        0x57 if bytes.len() == 2 => Some(Value::Int(i64::from(i16::from_le_bytes([
            bytes[0], bytes[1],
        ])))),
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
