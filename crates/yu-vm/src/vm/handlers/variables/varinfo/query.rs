use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::value::ElemType;
use yu_model::value::Value;

use crate::Vm;
use crate::VmError;
use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;

impl Vm {
    pub(crate) fn op_varinfo(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let varinfo_names: &[String] = &cmd.param_names;
        let mut target: Option<yu_model::expr::LValue> = None;
        let mut set: Option<yu_model::expr::LValue> = None;
        let mut op: Option<(u8, i64)> = None;

        let mut flags: smallvec::SmallVec<[(u8, i64); 8]> = smallvec::SmallVec::new();
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            match w.rec.kind {
                0 => set = Some(self.eval_lvalue_window(st, w)?),
                1 => target = Some(self.eval_lvalue_window(st, w)?),
                slot => {
                    let v = self.eval_window_ref(st, w)?;
                    if let Some(n) = v.as_int() {
                        flags.push((slot, n));

                        let name = varinfo_names.get(usize::from(slot)).map(String::as_str);
                        let is_helper = matches!(name, Some("INT" | "FLT" | "STR" | "NO"));
                        if op.is_none() && n != 0 && !is_helper {
                            op = Some((slot, n));
                        }
                    }
                }
            }
        }
        let (slot, _) = match op {
            Some(op) => op,
            None => {
                return Err(diag::fatal(
                    code::rt::CMD_SLOT,
                    Boundary::Script,
                    "VARINFO has no query item (manual: give at least TYPE/LENGTH/DIMNUM/DIMSIZE*)",
                )
                .into());
            }
        };
        let set = set.ok_or_else(|| {
            diag::fatal(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "VARINFO missing SET (the queried variable)",
            )
        })?;
        let set_var = set.var;
        let mut shape_dims: smallvec::SmallVec<[usize; 8]> = smallvec::SmallVec::new();
        let shape_ty = match self.var_shape_into(set_var, &mut shape_dims) {
            Some(ty) => ty,
            None => {
                return Err(diag::unimplemented(
                    code::rt::VAR_UNDECLARED,
                    Boundary::Script,
                    format!("VARINFO queries the undeclared variable {}", set_var.display()),
                )
                .into());
            }
        };
        let shape = (shape_ty, shape_dims.as_slice());

        let query = varinfo_names.get(usize::from(slot)).map(String::as_str);
        let ctx = crate::vm::handlers::variables::varinfo::compute::VarInfoQueryContext {
            shape,
            varinfo_names,
            flags: &flags,
        };
        let mut result_val = match self.compute_varinfo_query(st, &set, cmd, slot, &ctx, query)? {
            Some(value) => value,
            None => return Ok(StepOutcome::Continue),
        };

        if let (Value::Int(n), Some(t)) = (&result_val, &target) {
            let tvar = self.canonical_var(t.var);
            if tvar.id >= self.env.sys_count
                && self.var_type(tvar) == Some(ElemType::Int)
                && self.store.write_int_op(tvar, &t.indices, 0, *n)
            {
                return Ok(StepOutcome::Continue);
            }
            if matches!(self.var_type(t.var), Some(ElemType::Float)) {
                result_val = Value::Float(*n as f64);
            }
        }
        if let Some(t) = target {
            self.write_target(st, &t, &result_val)?;
        }
        Ok(StepOutcome::Continue)
    }
}
