use super::*;
impl Vm {
    pub(crate) fn eval_int_expr(&self, expr: IntExpr) -> Option<i64> {
        let read = |var: VarRef| self.store.scalar_int(var);
        Some(match expr {
            IntExpr::Const(value) => value,
            IntExpr::Var(var) => read(var)?,
            IntExpr::VarOpConst { var, op, value } => int_binary(op, read(var)?, value),
            IntExpr::ConstOpVar { value, op, var } => int_binary(op, value, read(var)?),
            IntExpr::VarOpVar { lhs, op, rhs } => int_binary(op, read(lhs)?, read(rhs)?),
        })
    }

    pub(crate) fn eval_str_parts_into(
        &self,
        st: &ExecState,
        script_id: u32,
        start: u32,
        len: u8,
        buf: &mut Vec<u8>,
    ) -> bool {
        buf.clear();
        let Some(table) = self
            .compiled
            .get(script_id as usize)
            .and_then(Option::as_ref)
        else {
            return false;
        };
        let start = start as usize;
        let parts = &table.str_parts[start..start + usize::from(len)];
        for &part in parts {
            match part {
                StrPart::Lit(span) => buf.extend_from_slice(table.str_bytes(span)),
                StrPart::Var(var) => {
                    let Some(bytes) = self.store.scalar_str(var) else {
                        return false;
                    };
                    buf.extend_from_slice(bytes);
                }
                StrPart::Arr1(var, idx_expr) => {
                    let Some(idx) = self.eval_expr_ref(st, script_id, idx_expr) else {
                        return false;
                    };
                    let Some(bytes) = self.store.array_str_1d(var, idx) else {
                        return false;
                    };
                    buf.extend_from_slice(bytes);
                }
                StrPart::Pstr(idx_expr) => {
                    let Some(n) = self.eval_expr_ref(st, script_id, idx_expr) else {
                        return false;
                    };
                    let Some(bytes) = self.str_sys_slice(st, 0, n) else {
                        return false;
                    };
                    buf.extend_from_slice(bytes);
                }
                StrPart::Rstr(idx_expr) => {
                    let Some(n) = self.eval_expr_ref(st, script_id, idx_expr) else {
                        return false;
                    };
                    let Some(bytes) = self.str_sys_slice(st, 1, n) else {
                        return false;
                    };
                    buf.extend_from_slice(bytes);
                }
                StrPart::Tstr(idx_expr) => {
                    let Some(n) = self.eval_expr_ref(st, script_id, idx_expr) else {
                        return false;
                    };
                    let Some(bytes) = self.str_sys_slice(st, 2, n) else {
                        return false;
                    };
                    buf.extend_from_slice(bytes);
                }
                StrPart::Int(expr) => {
                    let Some(value) = self.eval_expr_ref(st, script_id, expr) else {
                        return false;
                    };
                    push_i64_decimal(buf, value);
                }
            }
        }
        true
    }

    #[inline]
    pub(crate) fn eval_expr_stack_at(
        &self,
        st: &ExecState,
        script_id: u32,
        start: u32,
        len: u16,
    ) -> Option<i64> {
        let mut stack = [0i64; EVAL_STACK_CAP];
        let sp = self.eval_expr_stack(st, script_id, start, len, &mut stack)?;
        (sp == 1).then_some(stack[0])
    }

    #[inline]
    pub(crate) fn eval_expr_ref(
        &self,
        st: &ExecState,
        script_id: u32,
        expr: ExprRef,
    ) -> Option<i64> {
        match expr {
            ExprRef::Direct(i) => {
                let expr = self.compiled.get(script_id as usize)?.as_ref()?.direct[i as usize];
                if self.other.is_some() && matches!(expr, DirectExpr::Arg { .. }) {
                    return None;
                }
                expr.eval(&self.store, st)
            }
            ExprRef::Const(v) => Some(i64::from(v)),
            ExprRef::Var(var) => self.store.scalar_int(var),
            ExprRef::Code { start, len } => {
                let mut stack = [0i64; EVAL_STACK_CAP];
                let sp = self.eval_expr_stack(st, script_id, start, len, &mut stack)?;
                (sp == 1).then_some(stack[0])
            }
        }
    }

    pub(crate) fn eval_expr_stack(
        &self,
        st: &ExecState,
        script_id: u32,
        start: u32,
        len: u16,
        stack: &mut [i64; EVAL_STACK_CAP],
    ) -> Option<usize> {
        let table = self.compiled.get(script_id as usize)?.as_ref()?;
        let start = start as usize;
        let ops = &table.exprs[start..start + usize::from(len)];
        let mut sp = 0usize;
        for &op in ops {
            match op {
                ExprOp::ConstI32(v) => {
                    stack[sp] = i64::from(v);
                    sp += 1;
                }
                ExprOp::ConstPool(idx) => {
                    stack[sp] = table.ints[idx as usize];
                    sp += 1;
                }
                ExprOp::LoadVar(var) => {
                    stack[sp] = self.store.scalar_int(var)?;
                    sp += 1;
                }
                ExprOp::LoadArr1(var) => {
                    let idx = stack[sp - 1];
                    stack[sp - 1] = self.store.array_int_1d(var, idx)?;
                }
                ExprOp::LoadArr2(var) => {
                    let i1 = stack[sp - 1];
                    let i0 = stack[sp - 2];
                    sp -= 1;
                    stack[sp - 1] = self.store.array_int_2d(var, i0, i1)?;
                }
                ExprOp::LoadArrN { var, dims } => {
                    let d = usize::from(dims);
                    let base = sp - d;
                    let v = self.store.array_int_nd(var, &stack[base..sp])?;
                    stack[base] = v;
                    sp = base + 1;
                }
                ExprOp::LoadLc => {
                    stack[sp] = st.loops.last().map_or(0, |l| l.counter);
                    sp += 1;
                }
                ExprOp::LoadMouseX => {
                    stack[sp] = self.input.cursor().0;
                    sp += 1;
                }
                ExprOp::LoadMouseY => {
                    stack[sp] = self.input.cursor().1;
                    sp += 1;
                }
                ExprOp::LoadKeyCode(code) => {
                    stack[sp] = self.input.counter_code(i64::from(code));
                    sp += 1;
                }
                ExprOp::LoadCountCode(code) => {
                    stack[sp] = self.input.count_code(code);
                    sp += 1;
                }
                ExprOp::LoadPint => {
                    if self.other.is_some() {
                        return None;
                    }
                    let n = stack[sp - 1];
                    if !(1..=16).contains(&n) {
                        return None;
                    }
                    let frame = st.frames.last()?;
                    let v = match &frame.args[(n - 1) as usize] {
                        None => 0,
                        Some(Value::Int(i)) => *i,
                        _ => return None,
                    };
                    stack[sp - 1] = v;
                }
                ExprOp::LoadRint => {
                    if self.other.is_some() {
                        return None;
                    }
                    let n = stack[sp - 1];
                    if !(1..=16).contains(&n) {
                        return None;
                    }
                    let frame = st.frames.last()?;
                    let v = match &frame.ret[(n - 1) as usize] {
                        None => 0,
                        Some(Value::Int(i)) => *i,
                        _ => return None,
                    };
                    stack[sp - 1] = v;
                }
                ExprOp::LoadPflg => {
                    if self.other.is_some() {
                        return None;
                    }
                    let n = stack[sp - 1];
                    if !(1..=16).contains(&n) {
                        return None;
                    }
                    stack[sp - 1] = st
                        .frames
                        .last()
                        .map_or(0, |f| i64::from(f.arg_flags[(n - 1) as usize]));
                }
                ExprOp::LoadRflg => {
                    if self.other.is_some() {
                        return None;
                    }
                    let n = stack[sp - 1];
                    if !(1..=16).contains(&n) {
                        return None;
                    }
                    stack[sp - 1] = st
                        .frames
                        .last()
                        .map_or(0, |f| i64::from(f.ret_flags[(n - 1) as usize]));
                }
                ExprOp::LoadTint => {
                    let n = stack[sp - 1];
                    if !(1..=16).contains(&n) {
                        return None;
                    }
                    stack[sp - 1] = st.task_ints[(n - 1) as usize];
                }
                ExprOp::LoadInp => {
                    let idx = stack[sp - 1];
                    stack[sp - 1] = self.input.inp(idx).ok()?;
                }
                ExprOp::LoadSys(id) => {
                    if self.other.is_some() {
                        return None;
                    }
                    let v = crate::sysvar::read(self, st, VarRef::new(VarSpace::At, id), &[])
                        .ok()?
                        .as_int()?;
                    stack[sp] = v;
                    sp += 1;
                }
                ExprOp::LoadSysArr { id, dims } => {
                    if self.other.is_some() {
                        return None;
                    }
                    let d = usize::from(dims);
                    let base = sp - d;
                    let v = crate::sysvar::read(
                        self,
                        st,
                        VarRef::new(VarSpace::At, id),
                        &stack[base..sp],
                    )
                    .ok()?
                    .as_int()?;
                    stack[base] = v;
                    sp = base + 1;
                }
                ExprOp::Bin(bop) => {
                    let rhs = stack[sp - 1];
                    let lhs = stack[sp - 2];
                    sp -= 1;
                    stack[sp - 1] = int_binary(bop, lhs, rhs);
                }
                ExprOp::Neg => {
                    stack[sp - 1] = stack[sp - 1].wrapping_neg();
                }
                ExprOp::StrVarEqLit { var, span, ne } => {
                    let a = self.store.scalar_str(VarRef::new(VarSpace::Dollar, var))?;
                    let eq = a == table.str_bytes(span);
                    stack[sp] = i64::from(eq ^ ne);
                    sp += 1;
                }
                ExprOp::StrVarEqVar { lhs, rhs, ne } => {
                    let a = self.store.scalar_str(VarRef::new(VarSpace::Dollar, lhs))?;
                    let b = self.store.scalar_str(VarRef::new(VarSpace::Dollar, rhs))?;
                    stack[sp] = i64::from((a == b) ^ ne);
                    sp += 1;
                }
                ExprOp::StrArr1EqLit { var, span, ne } => {
                    let idx = stack[sp - 1];
                    let a = self
                        .store
                        .array_str_1d(VarRef::new(VarSpace::Dollar, var), idx)?;
                    let eq = a == table.str_bytes(span);
                    stack[sp - 1] = i64::from(eq ^ ne);
                }
                ExprOp::StrArr1EqVar { arr, var, ne } => {
                    let idx = stack[sp - 1];
                    let a = self
                        .store
                        .array_str_1d(VarRef::new(VarSpace::Dollar, arr), idx)?;
                    let b = self.store.scalar_str(VarRef::new(VarSpace::Dollar, var))?;
                    stack[sp - 1] = i64::from((a == b) ^ ne);
                }
                ExprOp::StrArr1EqArr1 { lhs, rhs, ne } => {
                    let ridx = stack[sp - 1];
                    let lidx = stack[sp - 2];
                    sp -= 1;
                    let a = self
                        .store
                        .array_str_1d(VarRef::new(VarSpace::Dollar, lhs), lidx)?;
                    let b = self
                        .store
                        .array_str_1d(VarRef::new(VarSpace::Dollar, rhs), ridx)?;
                    stack[sp - 1] = i64::from((a == b) ^ ne);
                }
                ExprOp::StrSysEqLit { which, span, ne } => {
                    let n = stack[sp - 1];
                    let a = self.str_sys_slice(st, which, n)?;
                    let eq = a == table.str_bytes(span);
                    stack[sp - 1] = i64::from(eq ^ ne);
                }
                ExprOp::StrSysEqVar { which, var, ne } => {
                    let n = stack[sp - 1];
                    let a = self.str_sys_slice(st, which, n)?;
                    let b = self.store.scalar_str(VarRef::new(VarSpace::Dollar, var))?;
                    stack[sp - 1] = i64::from((a == b) ^ ne);
                }
            }
        }
        Some(sp)
    }

    pub(crate) fn eval_call_arg_value(
        &self,
        st: &mut ExecState,
        script_id: u32,
        arg: CallArg,
    ) -> Option<Value> {
        let table = self.compiled.get(script_id as usize)?.as_ref()?;
        let _ = arg.ty;
        Some(match arg.expr {
            CallArgExpr::Int(expr) => Value::Int(self.eval_expr_ref(st, script_id, expr)?),
            CallArgExpr::StrLit(span) => {
                let mut buf = st.take_str_buf();
                buf.clear();
                buf.extend_from_slice(table.str_bytes(span));
                Value::Str(buf)
            }
            CallArgExpr::StrVar(var) => {
                let bytes = self.store.scalar_str(var)?;
                let mut buf = st.take_str_buf();
                buf.clear();
                buf.extend_from_slice(bytes);
                Value::Str(buf)
            }
            CallArgExpr::StrParts { start: ps, len: pl } => {
                let mut buf = st.take_str_buf();
                if !self.eval_str_parts_into(st, script_id, ps, pl, &mut buf) {
                    st.recycle_str_buf(buf);
                    return None;
                }
                Value::Str(buf)
            }
        })
    }
}
