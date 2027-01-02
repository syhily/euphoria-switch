use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;

use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::plan::EVAL_STACK_CAP;
use crate::vm::plan::ExprOp;
use crate::vm::plan::ExprRef;
use crate::vm::plan::int_binary;

impl Vm {
    #[inline]
    pub(crate) fn eval_expr_stack_at(&self, st: &ExecState, script_id: u32, start: u32, len: u16) -> Option<i64> {
        let mut stack = [0i64; EVAL_STACK_CAP];
        let sp = self.eval_expr_stack(st, script_id, start, len, &mut stack)?;
        (sp == 1).then_some(stack[0])
    }

    #[inline]
    pub(crate) fn eval_expr_ref(&self, st: &ExecState, script_id: u32, expr: ExprRef) -> Option<i64> {
        match expr {
            ExprRef::Direct(i) => {
                let expr = self.plans.compiled.get(script_id as usize)?.as_ref()?.direct[i as usize];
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
        let table = self.plans.compiled.get(script_id as usize)?.as_ref()?;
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
                    stack[sp] = self.inputs.input.cursor().0;
                    sp += 1;
                }
                ExprOp::LoadMouseY => {
                    stack[sp] = self.inputs.input.cursor().1;
                    sp += 1;
                }
                ExprOp::LoadKeyCode(code) => {
                    stack[sp] = self.inputs.input.counter_code(i64::from(code));
                    sp += 1;
                }
                ExprOp::LoadCountCode(code) => {
                    stack[sp] = self.inputs.input.count_code(code);
                    sp += 1;
                }
                ExprOp::LoadPint => {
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
                    let n = stack[sp - 1];
                    if !(1..=16).contains(&n) {
                        return None;
                    }
                    stack[sp - 1] = st.frames.last().map_or(0, |f| i64::from(f.arg_flags[(n - 1) as usize]));
                }
                ExprOp::LoadRflg => {
                    let n = stack[sp - 1];
                    if !(1..=16).contains(&n) {
                        return None;
                    }
                    stack[sp - 1] = st.frames.last().map_or(0, |f| i64::from(f.ret_flags[(n - 1) as usize]));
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
                    stack[sp - 1] = self.inputs.input.inp(idx).ok()?;
                }
                ExprOp::LoadSys(id) => {
                    let v = crate::sysvar::read(self, st, VarRef::new(VarSpace::At, id), &[])
                        .ok()?
                        .as_int()?;
                    stack[sp] = v;
                    sp += 1;
                }
                ExprOp::LoadSysArr { id, dims } => {
                    let d = usize::from(dims);
                    let base = sp - d;
                    let v = crate::sysvar::read(self, st, VarRef::new(VarSpace::At, id), &stack[base..sp])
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
                    let a = self.store.array_str_1d(VarRef::new(VarSpace::Dollar, var), idx)?;
                    let eq = a == table.str_bytes(span);
                    stack[sp - 1] = i64::from(eq ^ ne);
                }
                ExprOp::StrArr1EqVar { arr, var, ne } => {
                    let idx = stack[sp - 1];
                    let a = self.store.array_str_1d(VarRef::new(VarSpace::Dollar, arr), idx)?;
                    let b = self.store.scalar_str(VarRef::new(VarSpace::Dollar, var))?;
                    stack[sp - 1] = i64::from((a == b) ^ ne);
                }
                ExprOp::StrArr1EqArr1 { lhs, rhs, ne } => {
                    let ridx = stack[sp - 1];
                    let lidx = stack[sp - 2];
                    sp -= 1;
                    let a = self.store.array_str_1d(VarRef::new(VarSpace::Dollar, lhs), lidx)?;
                    let b = self.store.array_str_1d(VarRef::new(VarSpace::Dollar, rhs), ridx)?;
                    stack[sp - 1] = i64::from((a == b) ^ ne);
                }
                ExprOp::StrArr2EqLit { var, span, ne } => {
                    if sp < 2 {
                        return None;
                    }
                    let i1 = stack[sp - 1];
                    let i0 = stack[sp - 2];
                    let a = self.store.array_str_2d(VarRef::new(VarSpace::Dollar, var), i0, i1)?;
                    let eq = a == table.str_bytes(span);
                    sp -= 1;
                    stack[sp - 1] = i64::from(eq ^ ne);
                }
                ExprOp::StrArr2EqVar { arr, var, ne } => {
                    if sp < 2 {
                        return None;
                    }
                    let i1 = stack[sp - 1];
                    let i0 = stack[sp - 2];
                    let a = self.store.array_str_2d(VarRef::new(VarSpace::Dollar, arr), i0, i1)?;
                    let b = self.store.scalar_str(VarRef::new(VarSpace::Dollar, var))?;
                    sp -= 1;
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
}
