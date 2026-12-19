use yu_diag::Boundary;

use crate::code;
use crate::diag;
use crate::task::StepOutcome;
use crate::value::VarSpace;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;
use crate::vm::handlers::helpers::compound;
impl Vm {
    pub(crate) fn op_let(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        if (cmd.windows[0].rec.slot >> 8) == 0 {
            if let Some(plan) = &cmd.windows[0].lvalue_plan {
                let space = plan.var.space;
                if matches!(space, crate::value::VarSpace::At | crate::value::VarSpace::Dollar)
                    && plan.var.id >= self.sys_count
                {
                    if let Some(value) = &cmd.windows[1].const_value {
                        if let Some(indices) = self.lvalue_indices_fast(plan) {
                            self.store.write_owned(plan.var, &indices, value.clone())?;
                            return Ok(StepOutcome::Continue);
                        }
                    }
                }
            }
        }
        if cmd.windows.len() != 2 {
            return Err(diag::fatal(
                code::rt::CMD_WINDOWS,
                Boundary::Script,
                format!("LET window count {} != 2", cmd.windows.len()),
            )
            .into());
        }
        let mut lval = self.eval_lvalue_window(st, &cmd.windows[0])?;

        lval.var = self.canonical_var(lval.var);
        if matches!(lval.var.space, VarSpace::Other(_)) {
            return Err(diag::unimplemented(
                code::rt::EXPR_UNSUPPORTED,
                Boundary::Script,
                format!(
                    "write to the unevidenced variable space {:#04x} ({}); this write is ignored (DIV-RT-017)",
                    lval.var.space.prefix(),
                    lval.var.display()
                ),
            )
            .into());
        }

        if lval.var.id < self.sys_count {
            if let Some(outcome) = self.assign_system_var(st, &lval, cmd)? {
                return Ok(outcome);
            }
        }

        if lval.var.id < self.sys_count {
            let name = self
                .sysvars()
                .get(lval.var.id)
                .map(|d| d.name.clone())
                .unwrap_or_else(|| lval.var.display());
            return Err(diag::unimplemented(
                code::rt::SYSVAR_WRITE,
                Boundary::Script,
                format!(
                    "write to system variable {name} (manually assignable, but the write semantics are not evidenced); this write is ignored (DIV-RT-007)"
                ),
            )
            .into());
        }
        let rhs = self.eval_window(st, &cmd.windows[1])?;
        let code = (cmd.windows[0].rec.slot >> 8) as u8;
        if code == 0 {
            self.store.write_owned(lval.var, &lval.indices, rhs)?;
        } else {
            let cur = self.read_lvalue(&lval)?;
            let value = compound(code, &cur, &rhs)?;
            self.store.write(lval.var, &lval.indices, &value)?;
        }
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn lvalue_indices_fast(&self, plan: &crate::expr::LValuePlan) -> Option<smallvec::SmallVec<[i64; 4]>> {
        let mut indices: smallvec::SmallVec<[i64; 4]> = smallvec::SmallVec::new();
        for expr in &plan.indices {
            let value = match *expr {
                crate::expr::IndexExpr::Const(v) => v,
                crate::expr::IndexExpr::Var(var) => {
                    if var.space != crate::value::VarSpace::At || var.id < self.sys_count {
                        return None;
                    }
                    self.store.scalar_int(var)?
                }
                crate::expr::IndexExpr::VarOpConst { var, op, value } => {
                    if var.space != crate::value::VarSpace::At || var.id < self.sys_count {
                        return None;
                    }
                    let lhs = self.store.scalar_int(var)?;
                    match op {
                        0x2b => lhs.wrapping_add(value),
                        0x2d => lhs.wrapping_sub(value),
                        0x2a => lhs.wrapping_mul(value),
                        0x41 => lhs & value,
                        0x4f => lhs | value,
                        0x5e => lhs ^ value,
                        _ => return None,
                    }
                }
            };
            indices.push(value);
        }
        Some(indices)
    }
}
