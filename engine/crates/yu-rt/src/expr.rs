use yu_log::Boundary;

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
    fn read(&mut self, var: VarRef, indices: &[i64]) -> Result<Value, yu_log::Diag>;

    fn read_scalar_int(&mut self, var: VarRef) -> Result<Option<i64>, yu_log::Diag> {
        Ok(self.read(var, &[])?.as_int())
    }
}

pub struct Evaluator<'a, A: VarAccess + ?Sized = dyn VarAccess> {
    access: &'a mut A,
    codec: yu_format::Codec,

    int_flavor: bool,
}

impl<'a, A: VarAccess + ?Sized> Evaluator<'a, A> {
    pub fn new(access: &'a mut A) -> Self {
        Self {
            access,
            codec: yu_format::Codec::Cp932,
            int_flavor: false,
        }
    }

    pub fn with_codec(access: &'a mut A, codec: yu_format::Codec) -> Self {
        Self {
            access,
            codec,
            int_flavor: false,
        }
    }

    pub fn with_int_flavor(mut self) -> Self {
        self.int_flavor = true;
        self
    }

    pub fn eval_pooled(
        &mut self,
        window: &[u8],
        stack: &mut Vec<Slot>,
        instrs: &mut Vec<RawInstr>,
    ) -> Result<(), yu_log::Diag> {
        decode_pooled(window, instrs)?;
        self.eval_instrs(instrs, stack)
    }

    pub fn eval_instrs(
        &mut self,
        instrs: &[RawInstr],
        stack: &mut Vec<Slot>,
    ) -> Result<(), yu_log::Diag> {
        stack.clear();
        for (n, ins) in instrs.iter().enumerate() {
            self.step(ins, stack, n + 1 == instrs.len())?;
        }
        Ok(())
    }

    pub fn eval(&mut self, window: &[u8]) -> Result<Vec<Slot>, yu_log::Diag> {
        let instrs = decode(window)?;
        let mut stack: Vec<Slot> = Vec::new();
        for (i, ins) in instrs.iter().enumerate() {
            self.step(ins, &mut stack, i + 1 == instrs.len())?;
        }
        Ok(stack)
    }

    pub fn eval_value_pooled(
        &mut self,
        window: &[u8],
        stack: &mut Vec<Slot>,
        instrs: &mut Vec<RawInstr>,
    ) -> Result<Value, yu_log::Diag> {
        decode_pooled(window, instrs)?;
        self.eval_value_instrs(instrs, stack)
    }

    pub fn eval_value_instrs(
        &mut self,
        instrs: &[RawInstr],
        stack: &mut Vec<Slot>,
    ) -> Result<Value, yu_log::Diag> {
        self.eval_instrs(instrs, stack)?;
        match stack.pop() {
            Some(Slot::Val(v)) => Ok(v),
            Some(Slot::Ref(r)) => Err(diag::fatal(
                code::rt::EXPR_MALFORMED,
                Boundary::Script,
                format!(
                    "the evaluation result is a referenced variable slot ({}), not a value",
                    r.display()
                ),
            )),
            None => Err(diag::fatal(
                code::rt::EXPR_MALFORMED,
                Boundary::Script,
                "empty expression (no result)",
            )),
        }
    }

    pub fn eval_value(&mut self, window: &[u8]) -> Result<Value, yu_log::Diag> {
        let mut stack = self.eval(window)?;
        match stack.pop() {
            Some(Slot::Val(v)) => Ok(v),
            Some(Slot::Ref(r)) => Err(diag::fatal(
                code::rt::EXPR_MALFORMED,
                Boundary::Script,
                format!(
                    "the expression ends with a variable reference {}; a value is required here",
                    r.display()
                ),
            )),
            None => Err(diag::fatal(
                code::rt::EXPR_MALFORMED,
                Boundary::Script,
                "the expression window is empty",
            )),
        }
    }

    pub fn eval_lvalue(&mut self, window: &[u8]) -> Result<LValue, yu_log::Diag> {
        let instrs = decode(window)?;
        self.eval_lvalue_instrs(&instrs)
    }

    pub fn eval_lvalue_instrs(&mut self, instrs: &[RawInstr]) -> Result<LValue, yu_log::Diag> {
        let mut stack = Vec::new();
        self.eval_lvalue_instrs_with(instrs, &mut stack)
    }

    pub fn eval_lvalue_instrs_with(
        &mut self,
        instrs: &[RawInstr],
        stack: &mut Vec<Slot>,
    ) -> Result<LValue, yu_log::Diag> {
        stack.clear();
        if instrs.is_empty() {
            return Err(diag::fatal(
                code::rt::EXPR_MALFORMED,
                Boundary::Script,
                "the lvalue window is empty",
            ));
        }

        if instrs.len() == 1 {
            if let Some(r) = var_of(&instrs[0]) {
                return Ok(LValue {
                    var: r,
                    indices: smallvec::SmallVec::new(),
                });
            }
        }

        let body: &[RawInstr] = match instrs.last() {
            Some(last) if last.op == 0x29 => &instrs[..instrs.len() - 1],
            _ => instrs,
        };
        for ins in body {
            if matches!(ins.op, 0x56 | 0x76) {
                let r = var_of(ins).ok_or_else(|| {
                    diag::fatal(
                        code::rt::EXPR_MALFORMED,
                        Boundary::Script,
                        "the variable reference payload is not 3 bytes",
                    )
                })?;
                stack.push(Slot::Ref(r));
                continue;
            }
            self.step(ins, stack, false)?;
        }
        let at = stack
            .iter()
            .position(|s| matches!(s, Slot::Ref(_)))
            .ok_or_else(|| {
                diag::fatal(
                    code::rt::EXPR_MALFORMED,
                    Boundary::Script,
                    "the lvalue window has no variable reference",
                )
            })?;
        let mut indices = smallvec::SmallVec::<[i64; 4]>::new();
        for slot in stack.iter().skip(at + 1) {
            match slot {
                Slot::Val(Value::Int(v)) => indices.push(*v),
                Slot::Val(other) => {
                    return Err(diag::fatal(
                        code::rt::VAR_TYPE,
                        Boundary::Script,
                        format!("indices must be integers; got {}", other.type_name()),
                    ));
                }
                Slot::Ref(r) => {
                    return Err(diag::fatal(
                        code::rt::EXPR_MALFORMED,
                        Boundary::Script,
                        format!(
                            "the index list mixes in a variable reference {}",
                            r.display()
                        ),
                    ));
                }
            }
        }
        let var = match &stack[at] {
            Slot::Ref(r) => *r,
            Slot::Val(_) => unreachable!("at is determined by the Ref position"),
        };
        Ok(LValue { var, indices })
    }

    pub fn eval_simple(&mut self, expr: &SimpleExpr) -> Result<Value, yu_log::Diag> {
        match *expr {
            SimpleExpr::Const(value) => Ok(Value::Int(value)),
            SimpleExpr::Var(var) => match self.access.read_scalar_int(var)? {
                Some(value) => Ok(Value::Int(value)),
                None => self.access.read(var, &[]),
            },
            SimpleExpr::VarOpConst { var, op, value } => {
                let lhs = match self.access.read_scalar_int(var)? {
                    Some(value) => Value::Int(value),
                    None => self.access.read(var, &[])?,
                };
                binary(op, &lhs, &Value::Int(value))
            }
            SimpleExpr::ConstOpVar { value, op, var } => {
                let rhs = match self.access.read_scalar_int(var)? {
                    Some(value) => Value::Int(value),
                    None => self.access.read(var, &[])?,
                };
                binary(op, &Value::Int(value), &rhs)
            }
            SimpleExpr::VarOpVar { lhs, op, rhs } => {
                let a = match self.access.read_scalar_int(lhs)? {
                    Some(value) => Value::Int(value),
                    None => self.access.read(lhs, &[])?,
                };
                let b = match self.access.read_scalar_int(rhs)? {
                    Some(value) => Value::Int(value),
                    None => self.access.read(rhs, &[])?,
                };
                binary(op, &a, &b)
            }
        }
    }

    pub fn eval_lvalue_plan(&mut self, plan: &LValuePlan) -> Result<LValue, yu_log::Diag> {
        let mut values: smallvec::SmallVec<[Value; 4]> = smallvec::SmallVec::new();
        for expr in &plan.indices {
            values.push(match *expr {
                IndexExpr::Const(v) => Value::Int(v),
                IndexExpr::Var(var) => match self.access.read_scalar_int(var)? {
                    Some(value) => Value::Int(value),
                    None => self.access.read(var, &[])?,
                },
                IndexExpr::VarOpConst { var, op, value } => {
                    let lhs = match self.access.read_scalar_int(var)? {
                        Some(value) => Value::Int(value),
                        None => self.access.read(var, &[])?,
                    };
                    binary(op, &lhs, &Value::Int(value))?
                }
            });
        }
        let mut indices = smallvec::SmallVec::<[i64; 4]>::new();
        for value in values {
            match value {
                Value::Int(v) => indices.push(v),
                other => {
                    return Err(diag::fatal(
                        code::rt::VAR_TYPE,
                        Boundary::Script,
                        format!("indices must be integers; got {}", other.type_name()),
                    ));
                }
            }
        }
        Ok(LValue {
            var: plan.var,
            indices,
        })
    }

    fn step(
        &mut self,
        ins: &RawInstr,
        stack: &mut Vec<Slot>,
        is_last: bool,
    ) -> Result<(), yu_log::Diag> {
        match ins.op {
            0x42 if ins.payload.len() == 1 => {
                stack.push(Slot::Val(Value::Int(ins.payload[0] as i8 as i64)))
            }
            0x57 if ins.payload.len() == 2 => stack.push(Slot::Val(Value::Int(
                i16::from_le_bytes([ins.payload[0], ins.payload[1]]) as i64,
            ))),
            0x49 if ins.payload.len() == 4 => {
                stack.push(Slot::Val(Value::Int(i32::from_le_bytes([
                    ins.payload[0],
                    ins.payload[1],
                    ins.payload[2],
                    ins.payload[3],
                ]) as i64)))
            }
            0x4c if ins.payload.len() == 8 => {
                stack.push(Slot::Val(Value::Int(read_i64(&ins.payload)?)))
            }
            0x46 if ins.payload.len() == 8 => {
                let v = f64::from_bits(read_i64(&ins.payload)? as u64);

                stack.push(Slot::Val(if self.int_flavor {
                    Value::Int(crate::value::trunc_f64_to_i64(v))
                } else {
                    Value::Float(v)
                }));
            }
            0x4d => stack.push(Slot::Val(Value::Str(decode_string_literal_with(
                &ins.payload,
                self.codec,
            )?))),
            0x48 | 0x56 | 0x76 => {
                let r = var_of(ins).ok_or_else(|| {
                    malformed(ins, "the variable reference payload is not 3 bytes")
                })?;
                if ins.op == 0x48 {
                    let v = self.access.read(r, &[])?;

                    let v = if self.int_flavor {
                        match v {
                            Value::Float(f) => Value::Int(crate::value::trunc_f64_to_i64(f)),
                            other => other,
                        }
                    } else {
                        v
                    };
                    stack.push(Slot::Val(v));
                } else {
                    stack.push(Slot::Ref(r));
                }
            }
            0x29 => {
                let at = stack
                    .iter()
                    .rposition(|s| matches!(s, Slot::Ref(_)))
                    .ok_or_else(|| {
                        diag::fatal(
                            code::rt::EXPR_MALFORMED,
                            Boundary::Script,
                            "array indexing has no variable reference (engine 0x1a5ea family)",
                        )
                    })?;
                let var = match &stack[at] {
                    Slot::Ref(r) => *r,
                    Slot::Val(_) => unreachable!(),
                };
                let mut indices = smallvec::SmallVec::<[i64; 4]>::new();
                for slot in stack.iter().skip(at + 1) {
                    match slot {
                        Slot::Val(Value::Int(v)) => indices.push(*v),

                        Slot::Val(Value::Float(v)) if self.int_flavor => {
                            indices.push(crate::value::trunc_f64_to_i64(*v))
                        }
                        Slot::Val(other) => {
                            return Err(diag::fatal(
                                code::rt::VAR_TYPE,
                                Boundary::Script,
                                format!(
                                    "array indices must be integers; got {}",
                                    other.type_name()
                                ),
                            ));
                        }
                        Slot::Ref(r) => {
                            return Err(diag::fatal(
                                code::rt::EXPR_MALFORMED,
                                Boundary::Script,
                                format!("array indices mix in a reference {}", r.display()),
                            ));
                        }
                    }
                }
                let v = self.access.read(var, &indices)?;
                stack.truncate(at);
                stack.push(Slot::Val(v));
            }
            0x2c => {}
            0x21 | 0x25 | 0x26 | 0x2a | 0x2b | 0x2d | 0x2f | 0x3c | 0x3d | 0x3e | 0x41 | 0x4f
            | 0x53 | 0x5a | 0x5e | 0x7c => {
                let rhs = match stack.pop() {
                    Some(Slot::Val(v)) => v,
                    Some(Slot::Ref(r)) => self.access.read(r, &[])?,
                    None => {
                        if is_last && stack.is_empty() {
                            return Ok(());
                        }
                        return Err(underflow(ins));
                    }
                };
                let lhs = match stack.pop() {
                    Some(Slot::Val(v)) => v,
                    Some(Slot::Ref(r)) => self.access.read(r, &[])?,
                    None => {
                        if is_last {
                            stack.push(Slot::Val(rhs));
                            return Ok(());
                        }
                        return Err(underflow(ins));
                    }
                };
                let v = if self.int_flavor {
                    binary_int(ins.op, &lhs, &rhs)?
                } else {
                    binary(ins.op, &lhs, &rhs)?
                };
                stack.push(Slot::Val(v));
            }
            0x52 => {
                let v = pop_val(stack, ins, self.access)?;

                let v = if self.int_flavor {
                    let n = int_of(&v).ok_or_else(|| {
                        diag::fatal(
                            code::rt::VAR_TYPE,
                            Boundary::Script,
                            format!("unary - needs a number; got {}", v.type_name()),
                        )
                    })?;
                    Value::Int(n.wrapping_neg())
                } else {
                    v.neg()?
                };
                stack.push(Slot::Val(v));
            }
            0x69 => {
                let v = pop_val(stack, ins, self.access)?;
                stack.push(Slot::Val(v.cast_to_int()?));
            }
            0x73 => {
                let v = pop_val(stack, ins, self.access)?;
                stack.push(Slot::Val(v.cast_to_str()?));
            }
            other => {
                return Err(diag::unimplemented(
                    code::rt::EXPR_UNSUPPORTED,
                    Boundary::Script,
                    format!(
                        "expression opcode {other:#04x} (window offset {}) is not evidenced/implemented",
                        ins.offset
                    ),
                ));
            }
        }
        Ok(())
    }
}

fn underflow(ins: &RawInstr) -> yu_log::Diag {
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
) -> Result<Value, yu_log::Diag> {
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

fn binary_int(op: u8, lhs: &Value, rhs: &Value) -> Result<Value, yu_log::Diag> {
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

pub(crate) fn binary(op: u8, lhs: &Value, rhs: &Value) -> Result<Value, yu_log::Diag> {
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

fn split_record(window: &[u8], p: usize) -> Result<(usize, RawInstr), yu_log::Diag> {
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

pub fn decode_pooled(window: &[u8], out: &mut Vec<RawInstr>) -> Result<(), yu_log::Diag> {
    out.clear();
    let mut p = 0usize;
    while p < window.len() {
        let (next, ins) = split_record(window, p)?;
        out.push(ins);
        p = next;
    }
    Ok(())
}

pub fn decode(window: &[u8]) -> Result<Vec<RawInstr>, yu_log::Diag> {
    let mut out = Vec::new();
    let mut p = 0usize;
    while p < window.len() {
        let (next, ins) = split_record(window, p)?;
        out.push(ins);
        p = next;
    }
    Ok(out)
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

pub fn decode_self_delimited(
    window: &[u8],
    tail: &[u8],
    codec: yu_format::Codec,
) -> Option<(Vec<RawInstr>, usize)> {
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

fn scan_literal_term(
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

fn malformed(ins: &RawInstr, what: &str) -> yu_log::Diag {
    diag::fatal(
        code::rt::EXPR_MALFORMED,
        Boundary::Script,
        format!("{what} (op={:#04x} offset {})", ins.op, ins.offset),
    )
}

fn read_i64(payload: &[u8]) -> Result<i64, yu_log::Diag> {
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

pub fn decode_string_literal(payload: &[u8]) -> Result<Vec<u8>, yu_log::Diag> {
    decode_string_literal_with(payload, yu_format::Codec::Cp932)
}

pub fn decode_string_literal_with(
    payload: &[u8],
    codec: yu_format::Codec,
) -> Result<Vec<u8>, yu_log::Diag> {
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

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixed {
        scalar: Value,
        array: Vec<Value>,
    }

    impl VarAccess for Fixed {
        fn read(&mut self, var: VarRef, idx: &[i64]) -> Result<Value, yu_log::Diag> {
            if idx.is_empty() {
                let _ = var;
                Ok(self.scalar.clone())
            } else {
                Ok(self
                    .array
                    .get(idx[0] as usize)
                    .cloned()
                    .unwrap_or(Value::Int(0)))
            }
        }
    }

    fn ev(window: &[u8]) -> Result<Value, yu_log::Diag> {
        let mut acc = Fixed {
            scalar: Value::Int(5),
            array: vec![Value::Int(10), Value::Int(20)],
        };
        Evaluator::new(&mut acc).eval_value(window)
    }

    #[test]
    fn arithmetic_matches_manual_examples() {
        let mut w = vec![0x48, 3, 0, 0x40, 0x10, 0x00];
        w.extend_from_slice(&[0x42, 1, 0, 2, 0x2a, 0, 0, 0x42, 1, 0, 1, 0x2b, 0, 0]);
        assert_eq!(ev(&w).unwrap(), Value::Int(11));
    }

    #[test]
    fn int_flavor_truncates_float_literals_and_uses_i64_division() {
        let mut w = vec![0x42, 1, 0, 8, 0x42, 1, 0, 2, 0x2a, 0, 0];
        w.extend_from_slice(&[0x46, 8, 0]);
        w.extend_from_slice(&16.666666666666668f64.to_bits().to_le_bytes());
        w.push(0x2f);
        w.extend_from_slice(&[0, 0]);

        let mut acc = Fixed {
            scalar: Value::Int(8),
            array: Vec::new(),
        };
        let int = Evaluator::new(&mut acc)
            .with_int_flavor()
            .eval_value(&w)
            .expect("int flavor");
        assert_eq!(int, Value::Int(1), "16 / trunc(16.6667) = 1");

        let mut acc = Fixed {
            scalar: Value::Int(8),
            array: Vec::new(),
        };
        let float = Evaluator::new(&mut acc).eval_value(&w).expect("auto");
        assert!(
            matches!(float, Value::Float(v) if (v - 16.0 / 16.666666666666668).abs() < 1e-12),
            "reference: the float coefficient is 0.96, not 1; got {float:?}"
        );
    }

    /// `p0_fpcw_game.json` (the dynamic part on game/euphoriaHD.exe): the 2014 float evaluator —
    /// whose body changed and whose twin comes from the game's own startup code — and the
    /// rotation kernel produce the same values as the 0.474 ones under all three control words,
    /// i.e. the game build's engine arithmetic is IEEE double for every `double` as well; the
    /// recorded evaluator twin is the address check's.
    #[test]
    fn game_build_float_evaluator_and_rotation_kernel_match_the_sdk_under_every_control_word() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/p0_fpcw_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/p0_fpcw_game.flat.tsv"
        ));
        let mut compared = 0;
        for (path, value) in &game {
            if path.starts_with("game_euphoriaHD_exe.expression_evaluator.")
                || path.starts_with("game_euphoriaHD_exe.rotation_kernel_4x4_45.")
            {
                let sdk_path = path.replace("game_euphoriaHD_exe.", "dynamic.");
                assert_eq!(get(&sdk, &sdk_path), value, "{path}");
                compared += 1;
            }
        }
        // Every leaf of the two SDK sections is present in the game file.
        let sdk_leaves = sdk
            .iter()
            .filter(|(p, _)| {
                p.starts_with("dynamic.expression_evaluator.")
                    || p.starts_with("dynamic.rotation_kernel_4x4_45.")
            })
            .count();
        assert_eq!(compared, sdk_leaves);
        let diff = rows(include_str!(
            "../../../../reverse/evidence/p0_fpcw_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "expression_evaluator.identical"), "true");
        assert_eq!(get(&diff, "rotation_kernel_4x4_45.identical"), "true");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        assert_eq!(
            get(&diff, "twins.float_evaluator"),
            get(&check, "evaluators.0x7e064c.game")
        );
        assert_eq!(
            get(&diff, "twins.rotation_kernel"),
            get(&check, "code.rotation.harness")
        );
    }

    /// `p0_fpcw_vectors.json` `dynamic`: the CRT initialiser of both binaries leaves the x87
    /// control word at 0x27f (53-bit precision, round to nearest even) before any script runs,
    /// and the real float evaluator `0x41d940` then produces IEEE-double results — the same
    /// bits as Rust `f64`. (Under Unicorn's reset word 0x0000 the same packets are visibly
    /// lossy, which is why every harness run pins 0x27f.)
    #[test]
    fn float_packets_match_the_real_evaluator_under_the_crt_control_word() {
        use crate::test_evidence::{get, rows};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/p0_fpcw_vectors.flat.tsv"
        ));
        for key in [
            "harness_fpcw",
            "dynamic.crt_fp_initializer_from_reset_word.fpcw_canonical",
            "dynamic.game_crt_fp_initializer_from_reset_word.fpcw_canonical",
        ] {
            assert_eq!(get(&evidence, key).trim_matches('"'), "0x27f", "{key}");
        }
        let cases: [(&str, f64, u8, f64); 6] = [
            ("0.1+0.2", 0.1, 0x2b, 0.2),
            ("123456789.0*1.0", 123456789.0, 0x2a, 1.0),
            ("1.0/3.0", 1.0, 0x2f, 3.0),
            ("-7.9-2.9", -7.9, 0x2d, 2.9),
            ("0.1*0.2", 0.1, 0x2a, 0.2),
            ("123456789.0+1.0", 123456789.0, 0x2b, 1.0),
        ];
        for word in ["crt_word_0x027f", "library_word_0x037f", "ieee_double"] {
            for (name, a, op, b) in cases {
                let mut w = vec![0x46, 8, 0];
                w.extend_from_slice(&a.to_bits().to_le_bytes());
                w.extend_from_slice(&[0x46, 8, 0]);
                w.extend_from_slice(&b.to_bits().to_le_bytes());
                w.extend_from_slice(&[op, 1, 0, 0]);
                let Value::Float(got) = ev(&w).unwrap() else {
                    panic!("{name} must stay float");
                };
                let expected: f64 = get(
                    &evidence,
                    &format!("dynamic.expression_evaluator.{word}.{name}"),
                )
                .trim_matches('"')
                .parse()
                .unwrap();
                assert_eq!(got.to_bits(), expected.to_bits(), "{word} {name}");
            }
        }
        let lossy: f64 = get(
            &evidence,
            "dynamic.expression_evaluator.unicorn_reset_word_0x0000.123456789.0*1.0",
        )
        .trim_matches('"')
        .parse()
        .unwrap();
        assert_eq!(lossy, 123456792.0, "the 24-bit reset word rounds 123456789");
    }

    #[test]
    fn string_concat_and_compare() {
        let mut w = vec![0x4d, 5, 0, b'"', b'A', b'B', b'C', b'"'];
        w.extend_from_slice(&[0x4d, 6, 0, b'"', b'.', b'B', b'M', b'P', b'"', 0x2b, 0, 0]);
        assert_eq!(ev(&w).unwrap(), Value::Str(b"ABC.BMP".to_vec()));
    }

    #[test]
    fn array_load_uses_reference_and_index() {
        let w = [0x56, 3, 0, 0x40, 0x10, 0x00, 0x42, 1, 0, 1, 0x29, 1, 0, 0];
        assert_eq!(ev(&w).unwrap(), Value::Int(20));
    }

    #[test]
    fn literal_widths() {
        assert_eq!(ev(&[0x42, 1, 0, 0xff]).unwrap(), Value::Int(-1));
        assert_eq!(ev(&[0x57, 2, 0, 0xff, 0xff]).unwrap(), Value::Int(-1));
        assert_eq!(
            ev(&[0x49, 4, 0, 0x00, 0x00, 0x00, 0x80]).unwrap(),
            Value::Int(-2147483648)
        );
    }

    #[test]
    fn malformed_record_is_error() {
        assert!(ev(&[0x42, 5, 0, 1]).is_err());
    }

    #[test]
    fn lvalue_plan_matches_hot_array_assignment() {
        let raw = [
            0x56, 3, 0, 0x40, 0x0f, 0x05, 0x48, 3, 0, 0x40, 0x85, 0x05, 0x42, 1, 0, 1, 0x2d, 0, 0,
            0x2c, 0, 0, 0x48, 3, 0, 0x40, 0x30, 0, 0x29, 1, 0, 0,
        ];
        let instrs = decode(&raw).expect("decode");
        let plan = lvalue_plan(&instrs).expect("plan");
        assert_eq!(
            plan.indices,
            vec![
                IndexExpr::VarOpConst {
                    var: VarRef {
                        space: VarSpace::from_prefix(0x40),
                        id: 0x0585,
                    },
                    op: 0x2d,
                    value: 1,
                },
                IndexExpr::Var(VarRef {
                    space: VarSpace::from_prefix(0x40),
                    id: 0x0030,
                }),
            ]
        );

        let fixed = Fixed {
            scalar: Value::Int(5),
            array: Vec::new(),
        };
        let mut access = fixed;
        let mut eval = Evaluator::new(&mut access);
        let lv = eval.eval_lvalue_plan(&plan).expect("eval plan");
        let mut generic = Vec::new();
        let lv_generic = eval
            .eval_lvalue_instrs_with(&instrs, &mut generic)
            .expect("eval generic");
        assert_eq!(lv, lv_generic);
        assert_eq!(lv.indices.as_slice(), &[4, 5]);
    }

    #[test]
    fn lvalue_plan_falls_back_on_reference_index() {
        let raw = [
            0x56, 3, 0, 0x40, 0x10, 0x00, 0x56, 3, 0, 0x40, 0x11, 0x00, 0x29, 1, 0, 0,
        ];
        let instrs = decode(&raw).expect("decode");
        assert!(lvalue_plan(&instrs).is_none());
    }

    #[test]
    fn string_literal_tolerates_stale_operand_len() {
        let raw = [0x4d, 0x0c, 0x00, 0x22, b'a', 0x22];
        let instrs = decode(&raw).expect("stale len accepted");
        assert_eq!(instrs.len(), 1);
        assert_eq!(instrs[0].op, 0x4d);
        assert_eq!(instrs[0].payload, b"\"a\"");
        assert_eq!(
            decode_string_literal(&instrs[0].payload).unwrap(),
            b"a".to_vec()
        );
    }

    #[test]
    fn string_literal_still_requires_terminator_in_window() {
        let raw = [0x4d, 0x0c, 0x00, 0x22, b'a'];
        assert!(decode(&raw).is_err());
    }

    #[test]
    fn string_literal_scans_lead_bytes_with_active_codec() {
        let raw = [0x22, 0xa1, 0x69, 0xc5, 0x40, 0xa4, 0x68, 0xa1, 0x6a, 0x22];
        let out = decode_string_literal_with(&raw, yu_format::Codec::Big5).expect("big5 literal");
        assert_eq!(out, raw[1..9].to_vec());
    }

    #[test]
    fn lead_followed_by_term_is_single_byte_not_a_pair() {
        let raw = [0x22, 0xde, 0x22];
        let out = decode_string_literal_with(&raw, yu_format::Codec::Big5)
            .expect("the delimiter must close");
        assert_eq!(out, vec![0xde]);

        let raw = [0x22, 0xc5, 0x40, 0x22];
        let out = decode_string_literal_with(&raw, yu_format::Codec::Big5).expect("valid pair");
        assert_eq!(out, vec![0xc5, 0x40]);
    }

    #[test]
    fn scan_literal_term_stops_at_quote_after_invalid_trail() {
        let window = [0x22u8, 0xde, 0x22];
        let found = scan_literal_term(&window, &[], 1, 0x22, window.len(), yu_format::Codec::Big5);
        assert_eq!(found, Some(2));

        let window = [0x22u8, 0xc5, 0x40, 0x22];
        let found = scan_literal_term(&window, &[], 1, 0x22, window.len(), yu_format::Codec::Big5);
        assert_eq!(found, Some(3));

        let window = [0x22u8, 0x5c, 0x22, 0x5c, 0x22, 0x22];
        let found = scan_literal_term(&window, &[], 1, 0x22, window.len(), yu_format::Codec::Big5);
        assert_eq!(found, Some(5));
    }

    #[test]
    fn terminator_wins_over_escape_backslash() {
        let raw = [0x22u8, 0x5c, 0x22];
        let out =
            decode_string_literal_with(&raw, yu_format::Codec::Big5).expect("backslash literal");
        assert_eq!(out, vec![0x5c]);
        let out = decode_string_literal_with(&raw, yu_format::Codec::Cp932).expect("cp932 too");
        assert_eq!(out, vec![0x5c]);

        let raw = [0x22u8, 0x5c, 0x22, 0x22];
        let out = decode_string_literal_with(&raw, yu_format::Codec::Big5).expect("escaped quote");
        assert_eq!(out, vec![0x22]);
        let raw = [0x22u8, 0x5c, 0x22, 0x5c, 0x22, 0x22];
        let out =
            decode_string_literal_with(&raw, yu_format::Codec::Big5).expect("two escaped quotes");
        assert_eq!(out, vec![0x22, 0x22]);

        let raw = b"\"a\\nb\"";
        let out = decode_string_literal_with(raw, yu_format::Codec::Cp932).expect("newline escape");
        assert_eq!(out, vec![b'a', 0x0a, b'b']);
    }

    #[test]
    fn simple_expr_matches_generic_for_var_compare() {
        let raw = [0x48, 3, 0, 0x40, 0x10, 0x00, 0x42, 1, 0, 5, 0x3c, 0, 0];
        let instrs = decode(&raw).expect("decode");
        let plan = simple_expr(&instrs).expect("plan");
        let mut fixed = Fixed {
            scalar: Value::Int(3),
            array: Vec::new(),
        };
        let mut eval = Evaluator::new(&mut fixed);
        let simplified = eval.eval_simple(&plan).expect("simple");
        let generic = eval
            .eval_value_instrs(&instrs, &mut Vec::new())
            .expect("generic");
        assert_eq!(simplified, generic);
        assert_eq!(simplified, Value::Int(1));
    }
}

#[cfg(test)]
mod self_delimited_tests {
    use super::*;

    #[test]
    fn stale_window_length_from_0412_repack_is_completed() {
        let window = b"\x4d\x12\x00\x22\xc8\xb7\xb6\xa8\xbd\xe1\xca\xf8\xd3\xce\xcf\xb7\xc2\xf0";
        let tail = b"\x22";
        assert!(window_literal_unclosed(window, yu_format::Codec::Gbk));
        let (records, consumed) =
            decode_self_delimited(window, tail, yu_format::Codec::Gbk).expect("self-delimited");
        assert_eq!(records.len(), 1);
        assert_eq!(consumed, 19);
        assert_eq!(
            records[0].payload,
            b"\x22\xc8\xb7\xb6\xa8\xbd\xe1\xca\xf8\xd3\xce\xcf\xb7\xc2\xf0\x22"
        );
    }

    #[test]
    fn record_length_short_of_window_is_completed_from_tail() {
        let window = b"\x4d\x0c\x00\x22\xd0\xa1\xca\xb1\xba\xf2\xb5";
        let tail = b"\xc9\xd4\xad\x22";
        assert!(window_literal_unclosed(window, yu_format::Codec::Gbk));
        let (records, consumed) = decode_self_delimited(window, tail, yu_format::Codec::Gbk)
            .expect("self-delimited decode");
        assert_eq!(records.len(), 1);
        assert_eq!(consumed, 15);
        assert_eq!(
            records[0].payload,
            b"\x22\xd0\xa1\xca\xb1\xba\xf2\xb5\xc9\xd4\xad\x22"
        );
    }

    #[test]
    fn literal_dangling_lead_is_completed_from_tail() {
        let window = b"\x4d\x04\x00\x22\x99\xe1\x91";
        let tail = b"\x97\x22";
        assert!(window_literal_unclosed(window, yu_format::Codec::Gbk));
        let (records, consumed) = decode_self_delimited(window, tail, yu_format::Codec::Gbk)
            .expect("self-delimited decode");
        assert_eq!(records.len(), 1);
        assert_eq!(consumed, 9);
        assert_eq!(records[0].payload, b"\x22\x99\xe1\x91\x97\x22");
    }

    #[test]
    fn well_formed_window_matches_strict_decode() {
        let window = b"\x42\x01\x00\x01\x4d\x04\x00\x22\xd1\xe0\x22";
        assert!(!window_literal_unclosed(window, yu_format::Codec::Gbk));
        let (records, consumed) = decode_self_delimited(window, b"", yu_format::Codec::Gbk)
            .expect("self-delimited decode");
        assert_eq!(consumed, window.len());
        let strict = decode(window).expect("strict decode");
        assert_eq!(records.len(), strict.len());
        for (a, b) in records.iter().zip(&strict) {
            assert_eq!((a.op, &a.payload), (b.op, &b.payload));
        }
    }

    #[test]
    fn utf8_literal_is_preserved_at_every_window_tail_split() {
        let text = "é終😀";
        let mut payload = vec![b'"'];
        payload.extend_from_slice(text.as_bytes());
        payload.extend_from_slice(b"\\\"x\\\"!\"");
        let mut raw = vec![0x4d];
        raw.extend_from_slice(&(payload.len() as u16).to_le_bytes());
        raw.extend_from_slice(&payload);
        for split in 4..=raw.len() {
            let (records, consumed) =
                decode_self_delimited(&raw[..split], &raw[split..], yu_format::Codec::Utf8)
                    .unwrap_or_else(|| panic!("split={split}"));
            assert_eq!(consumed, raw.len(), "split={split}");
            assert_eq!(records.len(), 1, "split={split}");
            assert_eq!(records[0].payload, payload, "split={split}");
            let decoded =
                decode_string_literal_with(&records[0].payload, yu_format::Codec::Utf8).unwrap();
            assert_eq!(decoded, format!("{text}\"x\"!").as_bytes(), "split={split}");
        }
    }

    #[test]
    fn malformed_utf8_literal_keeps_bytes_and_ascii_terminator() {
        for bytes in [
            b"\xe3".as_slice(),
            b"\xe3\x81",
            b"\xf0\x9f\x98",
            b"\xe3A",
            b"\xff",
        ] {
            let mut payload = vec![b'"'];
            payload.extend_from_slice(bytes);
            payload.push(b'"');
            assert_eq!(
                scan_literal_term(
                    &payload,
                    &[],
                    1,
                    b'"',
                    payload.len(),
                    yu_format::Codec::Utf8
                ),
                Some(payload.len() - 1),
            );

            assert_eq!(
                decode_string_literal_with(&payload, yu_format::Codec::Utf8).unwrap(),
                bytes
            );
        }
    }

    #[test]
    fn unclosed_without_tail_is_none() {
        let window = b"\x4d\x04\x00\x22\x99\xe1\x91";
        assert!(decode_self_delimited(window, b"\x97", yu_format::Codec::Gbk).is_none());
    }
}

#[cfg(test)]
mod p3_eval_tag_tests {
    use super::*;
    use crate::test_evidence::{get, int, ints, rows};
    use std::collections::BTreeSet;

    struct EvalStore;

    impl VarAccess for EvalStore {
        fn read(&mut self, var: VarRef, indices: &[i64]) -> Result<Value, yu_log::Diag> {
            let bound = |detail: &str| {
                Err(diag::fatal(
                    code::rt::VAR_TYPE,
                    Boundary::Script,
                    detail.to_string(),
                ))
            };
            let flat = |dims: &[usize], values: &[i64]| -> Result<Value, yu_log::Diag> {
                if indices.len() != dims.len() {
                    return bound("array rank mismatch");
                }
                let mut index = 0usize;
                for (dim, value) in dims.iter().zip(indices) {
                    if *value < 0 || *value as usize >= *dim {
                        return bound("array index out of bounds");
                    }
                    index = index * *dim + *value as usize;
                }
                Ok(Value::Int(values[index]))
            };
            match var.id {
                1100 if indices.is_empty() => Ok(Value::Int(42)),
                1101 => flat(&[3], &[10, 20, 30]),
                1102 if indices.is_empty() => Ok(Value::Float(2.5)),
                1103 if indices.is_empty() => Ok(Value::Str(b"hi".to_vec())),
                1104 => flat(&[2, 3], &[1, 2, 3, 4, 5, 6]),
                1105 if indices.is_empty() => Ok(Value::Str(b"456".to_vec())),
                1106 => flat(&[3], &[1, 2, 0]),
                _ => Err(diag::fatal(
                    code::rt::VAR_UNDECLARED,
                    Boundary::Script,
                    format!("undeclared variable {}", var.id),
                )),
            }
        }
    }

    fn unhex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex byte"))
            .collect()
    }

    fn eval_int(window: &[u8]) -> Result<Value, yu_log::Diag> {
        let mut store = EvalStore;
        Evaluator::new(&mut store)
            .with_int_flavor()
            .eval_value(window)
    }

    fn eval_auto(window: &[u8]) -> Result<Value, yu_log::Diag> {
        let mut store = EvalStore;
        Evaluator::new(&mut store).eval_value(window)
    }

    fn string_literal(bytes: &[u8]) -> Vec<u8> {
        let mut out = vec![0x4d];
        out.extend_from_slice(&((bytes.len() + 2) as u16).to_le_bytes());
        out.push(b'"');
        out.extend_from_slice(bytes);
        out.push(b'"');
        out
    }

    #[test]
    fn real_evaluator_tags_match_0474_vectors() {
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/p3_eval_tags_vectors.flat.tsv"
        ));
        assert_eq!(int(get(&evidence, "handler_count")), 31);
        let tags = ints(get(&evidence, "handler_tags"));
        let exercised = ints(get(&evidence, "tags_exercised"));
        assert_eq!(tags.len(), 31);
        assert_eq!(exercised, tags);
        assert_eq!(
            tags,
            vec![
                0, 33, 37, 38, 41, 42, 43, 44, 45, 47, 60, 61, 62, 65, 66, 70, 72, 73, 76, 77, 79,
                82, 83, 86, 87, 90, 94, 105, 115, 118, 124
            ]
        );
        let names: BTreeSet<String> = evidence
            .iter()
            .filter_map(|(path, _)| path.strip_prefix("vectors."))
            .filter_map(|rest| rest.split('.').next())
            .map(str::to_string)
            .collect();
        let mut checked = 0usize;
        for name in &names {
            let base = format!("vectors.{name}");
            let kind = get(&evidence, &format!("{base}.kind")).trim_matches('"');
            let errors = ints(get(&evidence, &format!("{base}.errors")));
            if name == "string_concat_4095" || name == "string_concat_4096" {
                let total = if name.ends_with("4095") {
                    4095usize
                } else {
                    4096
                };
                assert_eq!(
                    int(get(&evidence, &format!("{base}.result_length"))) as usize,
                    total
                );
                assert_eq!(
                    get(&evidence, &format!("{base}.overflowed_slot")),
                    if total == 4096 { "true" } else { "false" }
                );
                assert_eq!(
                    get(&evidence, &format!("{base}.next_slot_first_byte")),
                    if total == 4096 { "0" } else { "66" }
                );
                assert_eq!(
                    ints(get(&evidence, &format!("{base}.temp_slot_malloc_bytes"))),
                    vec![4096, 4096]
                );
                assert_eq!(
                    int(get(&evidence, &format!("{base}.adjacent_temp_slot_bytes"))),
                    4096
                );
                let mut window = string_literal(&vec![b'A'; 3000]);
                window.extend_from_slice(&string_literal(&vec![b'B'; total - 3000]));
                window.extend_from_slice(&[0x2b, 0, 0]);
                let Value::Str(result) = eval_auto(&window).expect("string concatenation") else {
                    panic!("{name}: concatenation must produce a string");
                };
                assert_eq!(
                    result.len(),
                    total,
                    "{name}: the port keeps the full length"
                );
                assert!(result[..3000].iter().all(|b| *b == b'A'), "{name}");
                assert!(result[3000..].iter().all(|b| *b == b'B'), "{name}");
                checked += 1;
                continue;
            }
            let expr = unhex(get(&evidence, &format!("{base}.expression_hex")).trim_matches('"'));
            if !errors.is_empty() {
                let result = if kind == "int" {
                    eval_int(&expr)
                } else {
                    eval_auto(&expr)
                };
                assert!(result.is_err(), "{name}: expected engine error {errors:?}");
                checked += 1;
                continue;
            }
            if name == "tag_118_lvalue_ref" {
                let mut store = EvalStore;
                let lvalue = Evaluator::new(&mut store)
                    .eval_lvalue(&expr)
                    .expect("0x76 is an lvalue variable reference");
                assert_eq!(lvalue.var.id, 1100);
                assert!(lvalue.indices.is_empty());
                checked += 1;
                continue;
            }
            match kind {
                "int" => match eval_int(&expr).unwrap_or_else(|e| panic!("{name}: {e:?}")) {
                    Value::Int(v) => {
                        assert_eq!(v, int(get(&evidence, &format!("{base}.result"))), "{name}")
                    }
                    other => panic!("{name}: expected int, got {other:?}"),
                },
                "float" => match eval_auto(&expr).unwrap_or_else(|e| panic!("{name}: {e:?}")) {
                    Value::Float(v) => {
                        let expected =
                            crate::test_evidence::float(get(&evidence, &format!("{base}.result")));
                        assert_eq!(v.to_bits(), expected.to_bits(), "{name}");
                    }
                    other => panic!("{name}: expected float, got {other:?}"),
                },
                "string" => match eval_auto(&expr).unwrap_or_else(|e| panic!("{name}: {e:?}")) {
                    Value::Str(v) => {
                        let expected =
                            unhex(get(&evidence, &format!("{base}.result_hex")).trim_matches('"'));
                        assert_eq!(v, expected, "{name}");
                        assert_eq!(
                            v.len(),
                            int(get(&evidence, &format!("{base}.result_length"))) as usize,
                            "{name}"
                        );
                    }
                    other => panic!("{name}: expected string, got {other:?}"),
                },
                other => panic!("{name}: unknown kind {other}"),
            }
            checked += 1;
        }
        assert_eq!(checked, 63);
    }

    #[test]
    fn int64_and_float_to_int_boundaries_match_evaluator() {
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/p3_eval_tags_vectors.flat.tsv"
        ));
        for (name, expected) in [
            ("int64_max_add_1", i64::MIN),
            ("int64_min_sub_1", i64::MAX),
            ("int64_max_mul_2", -2),
            ("int64_min_mul_minus_1", i64::MIN),
            ("unary_neg_int64_min", i64::MIN),
            ("int64_min_div_minus_1", i64::MIN),
            ("int64_min_mod_minus_1", 0),
        ] {
            let base = format!("vectors.{name}");
            let expr = unhex(get(&evidence, &format!("{base}.expression_hex")).trim_matches('"'));
            assert_eq!(eval_int(&expr).unwrap(), Value::Int(expected), "{name}");
            assert_eq!(
                int(get(&evidence, &format!("{base}.result"))),
                expected,
                "{name}"
            );
            assert_eq!(get(&evidence, &format!("{base}.errors")), "[]", "{name}");
        }
        for name in [
            "float_to_int_1_9",
            "float_to_int_neg_1_9",
            "float_to_int_2_pow_63",
            "float_to_int_below_min",
            "float_to_int_pos_inf",
            "float_to_int_neg_inf",
            "float_to_int_nan",
        ] {
            let base = format!("vectors.{name}");
            let expr = unhex(get(&evidence, &format!("{base}.expression_hex")).trim_matches('"'));
            let instrs = decode(&expr).expect("float literal packet");
            let f = f64::from_le_bytes(instrs[0].payload.as_slice().try_into().unwrap());
            assert_eq!(
                crate::value::trunc_f64_to_i64(f),
                int(get(&evidence, &format!("{base}.result"))),
                "{name}"
            );
            assert_eq!(get(&evidence, &format!("{base}.errors")), "[]", "{name}");
        }
    }

    #[test]
    fn eval_tag_vectors_are_identical_on_the_game_build() {
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/p3_eval_tags_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/p3_eval_tags_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/p3_eval_tags_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "4");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        assert_eq!(
            get(&diff, "twins.int_eval"),
            get(&check, "code.eval_int.generated")
        );
        assert_eq!(
            get(&diff, "twins.float_eval"),
            get(&check, "code.eval_flt.generated")
        );
    }
}
