use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::value::Value;
use yu_model::value::VarSpace;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;

impl Vm {
    pub(crate) fn op_let(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        if (cmd.windows[0].rec.slot >> 8) == 0
            && let Some(plan) = &cmd.windows[0].lvalue_plan
        {
            let space = plan.var.space;
            let var = if space.is_legacy() {
                self.canonical_var(plan.var)
            } else {
                plan.var
            };
            if matches!(
                var.space,
                yu_model::value::VarSpace::At | yu_model::value::VarSpace::Dollar
            ) && var.id >= self.env.sys_count
                && let Some(indices) = self.lvalue_indices_fast(plan)
            {
                if let Some(value) = &cmd.windows[1].const_value {
                    self.store.write_owned(var, &indices, value.clone())?;
                    return Ok(StepOutcome::Continue);
                }
                if let Some(int_expr) = cmd.windows[1].int_expr
                    && let Some(n) = self.eval_int_expr(int_expr)
                {
                    self.store.write_owned(var, &indices, Value::Int(n))?;
                    return Ok(StepOutcome::Continue);
                }
                if let Some(yu_model::expr::SimpleExpr::Var(src)) = cmd.windows[1].simple {
                    let src = if src.space.is_legacy() {
                        self.canonical_var(src)
                    } else {
                        src
                    };
                    if matches!(
                        src.space,
                        yu_model::value::VarSpace::At | yu_model::value::VarSpace::Dollar
                    ) && src.id >= self.env.sys_count
                    {
                        if src.space == yu_model::value::VarSpace::At {
                            if let Some(n) = self.store.scalar_int(src) {
                                self.store.write_owned(var, &indices, Value::Int(n))?;
                                return Ok(StepOutcome::Continue);
                            }
                        } else if src.space == yu_model::value::VarSpace::Dollar {
                            if self.store.copy_scalar_str(var, src) {
                                return Ok(StepOutcome::Continue);
                            }
                            if let Some(bytes) = self.store.scalar_str(src).map(<[u8]>::to_vec) {
                                self.store.write_owned(var, &indices, Value::Str(bytes))?;
                                return Ok(StepOutcome::Continue);
                            }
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

        if lval.var.id < self.env.sys_count
            && let Some(outcome) = self.assign_system_var(st, &lval, cmd)?
        {
            return Ok(outcome);
        }

        if lval.var.id < self.env.sys_count {
            let name = self
                .sysvars()
                .get(lval.var.id)
                .map_or_else(|| lval.var.display(), |d| d.name.clone());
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

    pub(crate) fn lvalue_indices_fast(
        &self,
        plan: &yu_model::expr::LValuePlan,
    ) -> Option<smallvec::SmallVec<[i64; 4]>> {
        let mut indices: smallvec::SmallVec<[i64; 4]> = smallvec::SmallVec::new();
        for expr in &plan.indices {
            let value = match *expr {
                yu_model::expr::IndexExpr::Const(v) => v,
                yu_model::expr::IndexExpr::Var(var) => {
                    if var.space != yu_model::value::VarSpace::At || var.id < self.env.sys_count {
                        return None;
                    }
                    self.store.scalar_int(var)?
                }
                yu_model::expr::IndexExpr::VarOpConst { var, op, value } => {
                    if var.space != yu_model::value::VarSpace::At || var.id < self.env.sys_count {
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

pub fn compound(code: u8, cur: &Value, rhs: &Value) -> Result<Value, yu_diag::Diag> {
    let converted;
    let rhs = match (cur, rhs) {
        (Value::Int(_), Value::Float(f)) => {
            converted = Value::Int(yu_model::value::trunc_f64_to_i64(*f));
            &converted
        }
        _ => rhs,
    };
    Ok(match code {
        0 => rhs.clone(),
        1 => cur.add(rhs)?,
        2 => cur.sub(rhs)?,
        3 => cur.mul(rhs)?,
        4 | 5 => compound_div_rem(code, cur, rhs)?,
        6..=8 => compound_bitwise(code, cur, rhs)?,
        other => {
            return Err(diag::fatal(
                code::rt::CMD_SLOT,
                Boundary::Script,
                format!("LET compound-assign code {other} exceeds the corpus-observed range 0..8"),
            ));
        }
    })
}

pub(super) fn compound_div_rem(code: u8, cur: &Value, rhs: &Value) -> Result<Value, yu_diag::Diag> {
    match (cur, rhs) {
        (Value::Int(c), Value::Int(r)) => {
            if *r == 0 {
                Ok(cur.clone())
            } else if code == 4 {
                Ok(Value::Int(c.wrapping_div(*r)))
            } else {
                Ok(Value::Int(c.wrapping_rem(*r)))
            }
        }
        (Value::Float(c), other) => {
            let Some(r) = other.as_f64() else {
                return if code == 4 { cur.div(other) } else { cur.rem(other) };
            };
            if r == 0.0 {
                return Ok(cur.clone());
            }
            if code == 4 {
                Ok(Value::Float(c / r))
            } else {
                let (a, b) = (
                    yu_model::value::trunc_f64_to_i64(*c),
                    yu_model::value::trunc_f64_to_i64(r),
                );

                if b == 0 {
                    return Ok(cur.clone());
                }
                Ok(Value::Float(a.wrapping_rem(b) as f64))
            }
        }
        _ if code == 4 => cur.div(rhs),
        _ => cur.rem(rhs),
    }
}

pub(super) fn compound_bitwise(code: u8, cur: &Value, rhs: &Value) -> Result<Value, yu_diag::Diag> {
    if let Value::Float(c) = cur
        && let Some(r) = rhs.as_f64()
    {
        let (a, b) = (
            yu_model::value::trunc_f64_to_i64(*c),
            yu_model::value::trunc_f64_to_i64(r),
        );
        let v = match code {
            6 => a & b,
            7 => a | b,
            _ => a ^ b,
        };
        return Ok(Value::Float(v as f64));
    }
    match code {
        6 => cur.bitand(rhs),
        7 => cur.bitor(rhs),
        _ => cur.bitxor(rhs),
    }
}
