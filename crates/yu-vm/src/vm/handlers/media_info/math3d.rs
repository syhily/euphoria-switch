use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::value::Value;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;
use crate::vm::handlers::helpers::math3d_project;

impl Vm {
    pub(crate) fn op_math3d(&mut self, st: &ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        if cmd.windows.len() < 2 {
            return Err(diag::fatal(
                code::rt::CMD_WINDOWS,
                Boundary::Script,
                format!("MATH3D needs both INT+FLT array windows; got {}", cmd.windows.len()),
            )
            .into());
        }
        let mut int_var = None;
        let mut flt_var = None;
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let name = self.param_name(cmd.opcode, w.rec.kind).unwrap_or_default();
            let var = self.eval_lvalue_window(st, w)?.var;
            match name.as_str() {
                "INT" => int_var = Some(var),
                "FLT" => flt_var = Some(var),
                _ => {}
            }
        }
        let (Some(int_var), Some(flt_var)) = (int_var, flt_var) else {
            return Err(diag::fatal(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "MATH3D missing the INT/FLT array arguments",
            )
            .into());
        };

        let rd_i = |store: &yu_model::value::VariableStore, i: i64| -> i64 {
            store.read(int_var, &[i]).ok().and_then(|v| v.as_int()).unwrap_or(0)
        };
        let rd_f = |store: &yu_model::value::VariableStore, i: i64| -> f64 {
            store.read(flt_var, &[i]).ok().and_then(|v| v.as_f64()).unwrap_or(0.0)
        };
        let i1 = rd_i(&self.store, 1);
        let i2 = rd_i(&self.store, 2);
        let i4 = rd_i(&self.store, 4);
        let wsx = rd_i(&self.store, 5) as f64;
        let wsy = rd_i(&self.store, 6) as f64;
        let tip = rd_i(&self.store, 7);
        let (x, y, zx, zy) = math3d_project(crate::vm::handlers::helpers::Math3dProjection {
            lno: i1,
            lbg: i2,
            parent: i4,
            wsx,
            wsy,
            tip,
            pos_scale: self.math3d_position_scale,
            f: &|n| rd_f(&self.store, n),
        });
        let out_ty = self
            .store
            .shape(flt_var)
            .map(|(t, _)| t)
            .unwrap_or(yu_model::value::ElemType::Float);
        for (idx, value) in [(31i64, x), (32, y), (33, zx), (34, zy)] {
            let stored = if out_ty == yu_model::value::ElemType::Int {
                Value::Int(yu_model::value::trunc_f64_to_i64(value))
            } else {
                Value::Float(value)
            };

            let _ = self.store.write(flt_var, &[idx], &stored);
        }
        Ok(StepOutcome::Continue)
    }
}
