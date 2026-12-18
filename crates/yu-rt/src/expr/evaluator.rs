use super::*;
pub struct Evaluator<'a, A: VarAccess + ?Sized = dyn VarAccess> {
    pub(crate) access: &'a mut A,
    pub(crate) codec: yu_format::Codec,

    pub(crate) int_flavor: bool,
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
    ) -> Result<(), yu_diag::Diag> {
        decode_pooled(window, instrs)?;
        self.eval_instrs(instrs, stack)
    }

    pub fn eval_instrs(
        &mut self,
        instrs: &[RawInstr],
        stack: &mut Vec<Slot>,
    ) -> Result<(), yu_diag::Diag> {
        stack.clear();
        for (n, ins) in instrs.iter().enumerate() {
            self.step(ins, stack, n + 1 == instrs.len())?;
        }
        Ok(())
    }

    pub fn eval(&mut self, window: &[u8]) -> Result<Vec<Slot>, yu_diag::Diag> {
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
    ) -> Result<Value, yu_diag::Diag> {
        decode_pooled(window, instrs)?;
        self.eval_value_instrs(instrs, stack)
    }

    pub fn eval_value_instrs(
        &mut self,
        instrs: &[RawInstr],
        stack: &mut Vec<Slot>,
    ) -> Result<Value, yu_diag::Diag> {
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

    pub fn eval_value(&mut self, window: &[u8]) -> Result<Value, yu_diag::Diag> {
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

    pub fn eval_lvalue(&mut self, window: &[u8]) -> Result<LValue, yu_diag::Diag> {
        let instrs = decode(window)?;
        self.eval_lvalue_instrs(&instrs)
    }

    pub fn eval_lvalue_instrs(&mut self, instrs: &[RawInstr]) -> Result<LValue, yu_diag::Diag> {
        let mut stack = Vec::new();
        self.eval_lvalue_instrs_with(instrs, &mut stack)
    }

    pub fn eval_lvalue_instrs_with(
        &mut self,
        instrs: &[RawInstr],
        stack: &mut Vec<Slot>,
    ) -> Result<LValue, yu_diag::Diag> {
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

    pub fn eval_simple(&mut self, expr: &SimpleExpr) -> Result<Value, yu_diag::Diag> {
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

    pub fn eval_lvalue_plan(&mut self, plan: &LValuePlan) -> Result<LValue, yu_diag::Diag> {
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

    pub(crate) fn step(
        &mut self,
        ins: &RawInstr,
        stack: &mut Vec<Slot>,
        is_last: bool,
    ) -> Result<(), yu_diag::Diag> {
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
