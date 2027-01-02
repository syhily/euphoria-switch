use yu_model::value::Value;
use yu_model::value::VarRef;

use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::plan::CallArg;
use crate::vm::plan::CallArgExpr;
use crate::vm::plan::IntExpr;
use crate::vm::plan::StrPart;
use crate::vm::plan::int_binary;
use crate::vm::plan::push_i64_decimal;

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
        let Some(table) = self.plans.compiled.get(script_id as usize).and_then(Option::as_ref) else {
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
                StrPart::Arr2(var, i0_expr, i1_expr) => {
                    let Some(i0) = self.eval_expr_ref(st, script_id, i0_expr) else {
                        return false;
                    };
                    let Some(i1) = self.eval_expr_ref(st, script_id, i1_expr) else {
                        return false;
                    };
                    let Some(bytes) = self.store.array_str_2d(var, i0, i1) else {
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
    pub(crate) fn eval_call_arg_value(&self, st: &mut ExecState, script_id: u32, arg: CallArg) -> Option<Value> {
        let table = self.plans.compiled.get(script_id as usize)?.as_ref()?;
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
