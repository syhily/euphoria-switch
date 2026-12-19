use yu_diag::Boundary;

use crate::ElemType;
use crate::code;
use crate::diag;
use crate::task::StepOutcome;
use crate::value::Value;
use crate::value::VarRef;
use crate::value::VarSpace;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;
use crate::vm::handlers::build_varact_plan;
use crate::vm::handlers::helpers::ascii_case;
use crate::vm::handlers::helpers::copy_chars;
use crate::vm::handlers::helpers::cut_chars;
use crate::vm::handlers::helpers::fullwidth_case;
impl Vm {
    pub(crate) fn op_varact(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        self.varact_calls = self.varact_calls.saturating_add(1);
        if self.prof_commands {
            *self
                .prof_varact_sites
                .entry((self.cur_script, self.cur_pc))
                .or_insert(0) += 1;
        }
        let mut set: Option<crate::expr::LValue> = None;
        let mut letv: Option<crate::expr::LValue> = None;
        let mut flags: smallvec::SmallVec<[(u8, i64); 8]> = smallvec::SmallVec::new();
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            match w.rec.kind {
                0 => set = Some(self.eval_lvalue_window(st, w)?),
                1 => letv = Some(self.eval_lvalue_window(st, w)?),
                slot => {
                    let v = self.eval_window_ref(st, w)?;
                    if let Some(n) = v.as_int() {
                        flags.push((slot, n));
                    }
                }
            }
        }

        let fallback_plan;
        let plan = match &cmd.varact_plan {
            Some(plan) => plan,
            None => {
                fallback_plan = build_varact_plan(&cmd.param_names, &cmd.windows);
                &fallback_plan
            }
        };
        let present = |slot: u8| flags.iter().any(|(s, _)| *s == slot);
        let flag_slot = |slot: Option<u8>| slot.is_some_and(present);
        let num = |slot: Option<u8>| {
            slot.and_then(|slot| flags.iter().find(|(s, _)| *s == slot).map(|(_, v)| *v))
                .unwrap_or(0)
        };

        let set_missing = set.is_none();

        let set_lvalue = set.clone();
        let set = set.unwrap_or(crate::expr::LValue {
            var: VarRef::new(VarSpace::At, 0),
            indices: smallvec::SmallVec::new(),
        });
        let set_var = set.var;

        if let Some(t) = &letv {
            if t.var.id < self.sys_count {
                return Err(diag::unimplemented(
                    code::rt::SYSVAR_WRITE,
                    Boundary::Script,
                    format!(
                        "VARACT target is the system variable {} (write semantics not evidenced; DIV-RT-007)",
                        t.var.display()
                    ),
                )
                .into());
            }
        }
        if flag_slot(plan.type_slot) {
            self.varact_type_calls = self.varact_type_calls.saturating_add(1);

            let target = letv
                .as_ref()
                .or(set_lvalue.as_ref())
                .ok_or_else(|| diag::fatal(code::rt::CMD_SLOT, Boundary::Script, "VARACT missing SET/LET"))?;
            let ty = self.var_shape(target.var).map(|s| s.0).ok_or_else(|| {
                diag::unimplemented(
                    code::rt::VAR_UNDECLARED,
                    Boundary::Script,
                    format!("VARACT target not declared: {}", target.var.display()),
                )
            })?;
            let v = self.read_var(st, set_var, &set.indices)?;
            let converted = match ty {
                ElemType::Int => v.cast_to_int()?,
                ElemType::Float => Value::Float(v.as_f64().unwrap_or(0.0)),
                ElemType::Str => v.cast_to_str()?,
            };
            self.write_target(st, &target, &converted)?;
            return Ok(StepOutcome::Continue);
        }

        let any_g = plan.g_slots.iter().any(|(slot, _)| present(*slot));
        if flag_slot(plan.init_slot) || any_g {
            self.varact_init_calls = self.varact_init_calls.saturating_add(1);
            if !flag_slot(plan.init_slot) {
                return Ok(StepOutcome::Continue);
            }
            let mut masks = [0u8; 3];

            for (slot, mask) in &plan.g_slots {
                if let Some((family, bit)) = mask {
                    if present(*slot) {
                        masks[usize::from(*family)] |= 1 << bit;
                    }
                }
            }
            self.restore_globals(st, &masks)?;
            return Ok(StepOutcome::Continue);
        }
        if set_missing {
            return Err(diag::fatal(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "VARACT missing SET (the source variable)",
            )
            .into());
        }

        if flag_slot(plan.dimsize_slot) {
            let code = plan.dimsize_code;
            let operand = num(plan.dimsize_slot);
            let (_ty, dims) = self.var_shape(set_var).ok_or_else(|| {
                diag::unimplemented(
                    code::rt::VAR_UNDECLARED,
                    Boundary::Script,
                    format!("DIMSIZE target not declared: {}", set_var.display()),
                )
            })?;
            if dims.len() != 1 {
                return Err(diag::fatal(
                    code::rt::VAR_SHAPE,
                    Boundary::Script,
                    format!(
                        "DIMSIZE supports one-dimensional arrays only; target has {} dimensions",
                        dims.len()
                    ),
                )
                .into());
            }
            let old = dims[0] as i64;
            let new_len = match code {
                0 => operand,
                1 => old + operand,
                2 => old - operand,
                3 => old * operand,
                4 => {
                    if operand == 0 {
                        return Err(diag::fatal(code::rt::EXPR_DIV_ZERO, Boundary::Script, "DIMSIZE /= 0").into());
                    }
                    old / operand
                }
                other => {
                    return Err(diag::unimplemented(
                        code::rt::CMD_UNIMPLEMENTED,
                        Boundary::Script,
                        format!("DIMSIZE compound code {other} is not implemented"),
                    )
                    .into());
                }
            };
            self.store.resize_1d(set_var, new_len.max(0) as usize)?;
            return Ok(StepOutcome::Continue);
        }
        if flag_slot(plan.push_slot) || flag_slot(plan.pop_slot) {
            let push = flag_slot(plan.push_slot);
            let pos = num(if push { plan.push_slot } else { plan.pop_slot }).max(0) as usize;
            self.store.shift_1d(set_var, pos, push)?;
            return Ok(StepOutcome::Continue);
        }

        let target = letv
            .or(set_lvalue)
            .ok_or_else(|| diag::fatal(code::rt::CMD_SLOT, Boundary::Script, "VARACT missing SET/LET"))?;
        let codec = self.script_text_codec(st.script_id);
        let owned_fallback: Vec<u8>;
        let bytes: &[u8] = {
            let canon = self.canonical_var(set_var);
            if canon.id >= self.sys_count {
                match self.store.read_str(canon, &set.indices)? {
                    Some(bytes) => bytes,
                    None => {
                        return Err(diag::fatal(
                            code::rt::VAR_TYPE,
                            Boundary::Script,
                            "VARACT string ops need a string source variable",
                        )
                        .into());
                    }
                }
            } else {
                owned_fallback = match self.read_var(st, set_var, &set.indices)? {
                    Value::Str(bytes) => bytes,
                    other => {
                        return Err(diag::fatal(
                            code::rt::VAR_TYPE,
                            Boundary::Script,
                            format!(
                                "VARACT string ops need a string source variable; got {}",
                                other.type_name()
                            ),
                        )
                        .into());
                    }
                };
                &owned_fallback
            }
        };
        let out;
        self.varact_bytes = self.varact_bytes.saturating_add(bytes.len() as u64);
        if flag_slot(plan.copy_slot) || flag_slot(plan.cut_slot) {
            let pos = num(plan.pos_slot).max(1) as usize;
            let len = num(plan.length_slot).max(0) as usize;
            out = if flag_slot(plan.copy_slot) {
                self.varact_ops[0] = self.varact_ops[0].saturating_add(1);
                copy_chars(&bytes, pos, len, codec)
            } else {
                self.varact_ops[1] = self.varact_ops[1].saturating_add(1);
                cut_chars(&bytes, pos, len, codec)
            };
        } else if flag_slot(plan.upper_slot) {
            self.varact_ops[2] = self.varact_ops[2].saturating_add(1);
            out = ascii_case(&bytes, true, codec);
        } else if flag_slot(plan.upper2_slot) {
            self.varact_ops[3] = self.varact_ops[3].saturating_add(1);
            out = fullwidth_case(&bytes, true, codec);
        } else if flag_slot(plan.lower_slot) {
            self.varact_ops[4] = self.varact_ops[4].saturating_add(1);
            out = ascii_case(&bytes, false, codec);
        } else if flag_slot(plan.lower2_slot) {
            self.varact_ops[5] = self.varact_ops[5].saturating_add(1);
            out = fullwidth_case(&bytes, false, codec);
        } else if flag_slot(plan.hantozen_slot) {
            self.varact_ops[6] = self.varact_ops[6].saturating_add(1);

            out = crate::case_tables::hantozen_with(&bytes, codec);
        } else if flag_slot(plan.zentohan_slot) {
            self.varact_ops[7] = self.varact_ops[7].saturating_add(1);

            out = crate::case_tables::zentohan_with(&bytes, codec);
        } else {
            return Err(diag::unimplemented(
                code::rt::CMD_UNIMPLEMENTED,
                Boundary::Script,
                "VARACT has no recognized operation item (INIT/G_* have no manual page; DIV-RT-011)",
            )
            .into());
        }
        self.write_target_owned(st, &target, Value::Str(out))?;
        Ok(StepOutcome::Continue)
    }
}
