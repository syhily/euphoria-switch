use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::value::ElemType;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::VaractPlan;
use crate::vm::Vm;
use crate::vm::VmError;
use crate::vm::handlers::build_varact_plan;
use crate::vm::handlers::char_ops::ascii_case;
use crate::vm::handlers::char_ops::copy_chars;
use crate::vm::handlers::char_ops::cut_chars;
use crate::vm::handlers::char_ops::fullwidth_case;

fn slot_present(flags: &[(u8, i64)], slot: u8) -> bool {
    flags.iter().any(|(s, _)| *s == slot)
}

fn flag_slot(flags: &[(u8, i64)], slot: Option<u8>) -> bool {
    slot.is_some_and(|slot| slot_present(flags, slot))
}

fn slot_num(flags: &[(u8, i64)], slot: Option<u8>) -> i64 {
    slot.and_then(|slot| flags.iter().find(|(s, _)| *s == slot).map(|(_, v)| *v))
        .unwrap_or(0)
}

impl Vm {
    pub(crate) fn op_varact(&mut self, st: &ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        self.prof.varact_calls = self.prof.varact_calls.saturating_add(1);
        if self.prof.commands {
            *self
                .prof
                .varact_sites
                .entry((self.cur_script, self.cur_pc))
                .or_insert(0) += 1;
        }
        let mut set: Option<yu_model::expr::LValue> = None;
        let mut letv: Option<yu_model::expr::LValue> = None;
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

        let set_missing = set.is_none();

        let set_lvalue = set.clone();
        let set = set.unwrap_or(yu_model::expr::LValue {
            var: VarRef::new(VarSpace::At, 0),
            indices: smallvec::SmallVec::new(),
        });
        let set_var = set.var;

        if let Some(t) = &letv
            && t.var.id < self.sys_count
        {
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

        if let Some(done) = self.varact_type(
            st,
            letv.as_ref(),
            set_lvalue.as_ref(),
            set_var,
            &set.indices,
            plan,
            &flags,
        )? {
            return Ok(done);
        }
        if let Some(done) = self.varact_init(st, plan, &flags)? {
            return Ok(done);
        }
        if set_missing {
            return Err(diag::fatal(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "VARACT missing SET (the source variable)",
            )
            .into());
        }
        if let Some(done) = self.varact_dimsize(plan, &flags, set_var)? {
            return Ok(done);
        }
        if let Some(done) = self.varact_shift(plan, &flags, set_var)? {
            return Ok(done);
        }
        self.varact_string_op(
            st,
            letv.as_ref(),
            set_lvalue.as_ref(),
            set_var,
            &set.indices,
            plan,
            &flags,
        )
    }

    fn varact_type(
        &mut self,
        st: &ExecState,
        letv: Option<&yu_model::expr::LValue>,
        set_lvalue: Option<&yu_model::expr::LValue>,
        set_var: VarRef,
        set_indices: &[i64],
        plan: &VaractPlan,
        flags: &[(u8, i64)],
    ) -> Result<Option<StepOutcome>, VmError> {
        if !flag_slot(flags, plan.type_slot) {
            return Ok(None);
        }
        self.prof.varact_type_calls = self.prof.varact_type_calls.saturating_add(1);

        let target = letv
            .or(set_lvalue)
            .ok_or_else(|| diag::fatal(code::rt::CMD_SLOT, Boundary::Script, "VARACT missing SET/LET"))?;
        let ty = self.var_shape(target.var).map(|s| s.0).ok_or_else(|| {
            diag::unimplemented(
                code::rt::VAR_UNDECLARED,
                Boundary::Script,
                format!("VARACT target not declared: {}", target.var.display()),
            )
        })?;
        let v = self.read_var(st, set_var, set_indices)?;
        let converted = match ty {
            ElemType::Int => v.cast_to_int()?,
            ElemType::Float => Value::Float(v.as_f64().unwrap_or(0.0)),
            ElemType::Str => v.cast_to_str()?,
        };
        self.write_target(st, target, &converted)?;
        Ok(Some(StepOutcome::Continue))
    }

    fn varact_init(
        &mut self,
        st: &ExecState,
        plan: &VaractPlan,
        flags: &[(u8, i64)],
    ) -> Result<Option<StepOutcome>, VmError> {
        let any_g = plan.g_slots.iter().any(|(slot, _)| slot_present(flags, *slot));
        if !flag_slot(flags, plan.init_slot) && !any_g {
            return Ok(None);
        }
        self.prof.varact_init_calls = self.prof.varact_init_calls.saturating_add(1);
        if !flag_slot(flags, plan.init_slot) {
            return Ok(Some(StepOutcome::Continue));
        }
        let mut masks = [0u8; 3];

        for (slot, mask) in &plan.g_slots {
            if let Some((family, bit)) = mask
                && slot_present(flags, *slot)
            {
                masks[usize::from(*family)] |= 1 << bit;
            }
        }
        self.restore_globals(st, &masks)?;
        Ok(Some(StepOutcome::Continue))
    }

    fn varact_dimsize(
        &mut self,
        plan: &VaractPlan,
        flags: &[(u8, i64)],
        set_var: VarRef,
    ) -> Result<Option<StepOutcome>, VmError> {
        if !flag_slot(flags, plan.dimsize_slot) {
            return Ok(None);
        }
        let code = plan.dimsize_code;
        let operand = slot_num(flags, plan.dimsize_slot);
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
        Ok(Some(StepOutcome::Continue))
    }

    fn varact_shift(
        &mut self,
        plan: &VaractPlan,
        flags: &[(u8, i64)],
        set_var: VarRef,
    ) -> Result<Option<StepOutcome>, VmError> {
        if !flag_slot(flags, plan.push_slot) && !flag_slot(flags, plan.pop_slot) {
            return Ok(None);
        }
        let push = flag_slot(flags, plan.push_slot);
        let pos = slot_num(flags, if push { plan.push_slot } else { plan.pop_slot }).max(0) as usize;
        self.store.shift_1d(set_var, pos, push)?;
        Ok(Some(StepOutcome::Continue))
    }

    fn varact_string_op(
        &mut self,
        st: &ExecState,
        letv: Option<&yu_model::expr::LValue>,
        set_lvalue: Option<&yu_model::expr::LValue>,
        set_var: VarRef,
        set_indices: &[i64],
        plan: &VaractPlan,
        flags: &[(u8, i64)],
    ) -> Result<StepOutcome, VmError> {
        let target = letv
            .or(set_lvalue)
            .ok_or_else(|| diag::fatal(code::rt::CMD_SLOT, Boundary::Script, "VARACT missing SET/LET"))?;
        let codec = self.script_text_codec(st.script_id);
        let owned_fallback: Vec<u8>;
        let bytes: &[u8] = {
            let canon = self.canonical_var(set_var);
            if canon.id >= self.sys_count {
                match self.store.read_str(canon, set_indices)? {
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
                owned_fallback = match self.read_var(st, set_var, set_indices)? {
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

        self.prof.varact_bytes = self.prof.varact_bytes.saturating_add(bytes.len() as u64);
        let out = if flag_slot(flags, plan.copy_slot) || flag_slot(flags, plan.cut_slot) {
            let pos = slot_num(flags, plan.pos_slot).max(1) as usize;
            let len = slot_num(flags, plan.length_slot).max(0) as usize;
            if flag_slot(flags, plan.copy_slot) {
                self.prof.varact_ops[0] = self.prof.varact_ops[0].saturating_add(1);
                copy_chars(bytes, pos, len, codec)
            } else {
                self.prof.varact_ops[1] = self.prof.varact_ops[1].saturating_add(1);
                cut_chars(bytes, pos, len, codec)
            }
        } else if flag_slot(flags, plan.upper_slot) {
            self.prof.varact_ops[2] = self.prof.varact_ops[2].saturating_add(1);
            ascii_case(bytes, true, codec)
        } else if flag_slot(flags, plan.upper2_slot) {
            self.prof.varact_ops[3] = self.prof.varact_ops[3].saturating_add(1);
            fullwidth_case(bytes, true, codec)
        } else if flag_slot(flags, plan.lower_slot) {
            self.prof.varact_ops[4] = self.prof.varact_ops[4].saturating_add(1);
            ascii_case(bytes, false, codec)
        } else if flag_slot(flags, plan.lower2_slot) {
            self.prof.varact_ops[5] = self.prof.varact_ops[5].saturating_add(1);
            fullwidth_case(bytes, false, codec)
        } else if flag_slot(flags, plan.hantozen_slot) {
            self.prof.varact_ops[6] = self.prof.varact_ops[6].saturating_add(1);

            crate::case_tables::hantozen_with(bytes, codec)
        } else if flag_slot(flags, plan.zentohan_slot) {
            self.prof.varact_ops[7] = self.prof.varact_ops[7].saturating_add(1);

            crate::case_tables::zentohan_with(bytes, codec)
        } else {
            return Err(diag::unimplemented(
                code::rt::CMD_UNIMPLEMENTED,
                Boundary::Script,
                "VARACT has no recognized operation item (INIT/G_* have no manual page; DIV-RT-011)",
            )
            .into());
        };
        self.write_target_owned(st, target, Value::Str(out))?;
        Ok(StepOutcome::Continue)
    }
}
