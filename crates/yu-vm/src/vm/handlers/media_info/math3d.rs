use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::value::Value;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;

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
        let (x, y, zx, zy) = math3d_project(Math3dProjection {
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

            if let Err(d) = self.store.write(flt_var, &[idx], &stored) {
                self.report(d);
            }
        }
        Ok(StepOutcome::Continue)
    }
}

pub struct Math3dProjection<'a> {
    pub lno: i64,
    pub lbg: i64,
    pub parent: i64,
    pub wsx: f64,
    pub wsy: f64,
    pub tip: i64,
    pub pos_scale: f64,
    pub f: &'a dyn Fn(i64) -> f64,
}

pub fn math3d_project(input: Math3dProjection<'_>) -> (f64, f64, f64, f64) {
    let Math3dProjection {
        lno,
        lbg,
        parent,
        wsx,
        wsy,
        tip,
        pos_scale,
        f,
    } = input;
    let cam_x = f(3) * pos_scale + f(28);
    let cam_y = f(4) * pos_scale + f(29);
    let cam_z = f(5) + f(30);
    let def_z = f(27);
    let mx = f(20) / 100.0;
    let my = f(21) / 100.0;
    if tip != 0 {
        let x = f(13) * pos_scale - f(18) * f(16) / 100.0;
        let y = f(14) * pos_scale - f(19) * f(17) / 100.0;
        return (x, y, f(16), f(17));
    }

    let z_bg = ((cam_z + def_z - f(8)) / 100.0).exp2();
    let mut z_layer = ((cam_z + def_z - f(15)) / 100.0).exp2();
    let mut x = ((f(6) - f(9)) - cam_x * mx) * z_bg + f(11) * mx + wsx * 0.5;
    let mut y = f(12) * my + wsy * 0.5 + ((f(7) - f(10)) - cam_y * my) * z_bg;
    if lno != lbg {
        let bx = f(9) * z_bg + x;
        let by = y + f(10) * z_bg;
        if parent == 0 {
            x = bx + (f(13) * pos_scale * mx - f(18)) * z_layer;
            y = by + (f(14) * pos_scale * my - f(19)) * z_layer;
        } else {
            z_layer = ((cam_z + def_z - f(24)) / 100.0).exp2();
            x = bx + (((f(13) + f(22)) * pos_scale * mx - f(18)) - f(25)) * z_layer;
            y = by + (((f(14) + f(23)) * pos_scale * my - f(19)) - f(26)) * z_layer;
        }
    }
    x += f(18) * (100.0 - f(16)) * z_layer / 100.0;
    y += f(19) * (100.0 - f(17)) * z_layer / 100.0;
    (x, y, f(16) * z_layer, f(17) * z_layer)
}
