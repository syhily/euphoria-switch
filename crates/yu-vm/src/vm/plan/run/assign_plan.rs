use crate::Vm;
use crate::VmError;
use crate::task::StepOutcome;
use crate::vm::ExecState;
use crate::vm::plan::EVAL_STACK_CAP;
use crate::vm::plan::Plan;

impl Vm {
    #[inline]
    pub(super) fn run_assign_plan(
        &mut self,
        st: &ExecState,
        script_id: u32,
        plan: Plan,
    ) -> Result<Option<StepOutcome>, VmError> {
        match plan {
            Plan::LetArray {
                var,
                dims,
                op: compound_op,
                code_len,
                code_start,
            } => {
                let mut stack = [0i64; EVAL_STACK_CAP];
                let Some(sp) = self.eval_expr_stack(st, script_id, code_start, code_len, &mut stack) else {
                    return Ok(None);
                };
                let d = usize::from(dims);
                if sp != d + 1 {
                    return Ok(None);
                }
                if !self.store.write_array_int_op(var, &stack[..d], compound_op, stack[d]) {
                    return Ok(None);
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::LetStrLit { var, span } => {
                let Some(table) = self.plans.compiled.get(script_id as usize).and_then(Option::as_ref) else {
                    return Ok(None);
                };
                let bytes = table.str_bytes(span);
                if !self.store.write_scalar_str(var, bytes) {
                    return Ok(None);
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::LetStrVar { dst, src } => {
                if !self.store.copy_scalar_str(dst, src) {
                    return Ok(None);
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::LetStrArray {
                var,
                dims,
                code_start,
                code_len,
                parts_start,
                parts_len,
            } => {
                let mut stack = [0i64; EVAL_STACK_CAP];
                let Some(sp) = self.eval_expr_stack(st, script_id, code_start, code_len, &mut stack) else {
                    return Ok(None);
                };
                let d = usize::from(dims);
                if sp != d {
                    return Ok(None);
                }
                let mut scratch = std::mem::take(&mut self.scratch.str_scratch);
                let ok = self.eval_str_parts_into(st, script_id, parts_start, parts_len, &mut scratch)
                    && self.store.write_array_str(var, &stack[..d], &scratch).is_ok();
                self.scratch.str_scratch = scratch;
                if !ok {
                    return Ok(None);
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::LetStrParts { var, start, len } => {
                let mut scratch = std::mem::take(&mut self.scratch.str_scratch);
                let ok = self.eval_str_parts_into(st, script_id, start, len, &mut scratch)
                    && self.store.write_scalar_str(var, &scratch);
                self.scratch.str_scratch = scratch;
                if !ok {
                    return Ok(None);
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::DeclareFloat { var, pool_idx } => {
                let bits = self.plans.compiled[script_id as usize]
                    .as_ref()
                    .expect("script compiled")
                    .ints[pool_idx as usize] as u64;
                self.store.reset_scalar_float(var, f64::from_bits(bits));
                Ok(Some(StepOutcome::Continue))
            }
            Plan::DeclareStrLit { var, span } => {
                let Some(table) = self.plans.compiled.get(script_id as usize).and_then(Option::as_ref) else {
                    return Ok(None);
                };
                let bytes = table.str_bytes(span);
                self.store.reset_scalar_str(var, bytes);
                Ok(Some(StepOutcome::Continue))
            }
            Plan::DeclareStrVar { dst, src } => {
                if !self.store.reset_scalar_str_from(dst, src) {
                    return Ok(None);
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::DeclareStrParts { var, start, len } => {
                let mut scratch = std::mem::take(&mut self.scratch.str_scratch);
                let ok = self.eval_str_parts_into(st, script_id, start, len, &mut scratch);
                if ok {
                    self.store.reset_scalar_str(var, &scratch);
                }
                self.scratch.str_scratch = scratch;
                if !ok {
                    return Ok(None);
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::VarInfo(index) => {
                if self.apply_compiled_varinfo(st, script_id, index) {
                    Ok(Some(StepOutcome::Continue))
                } else {
                    Ok(None)
                }
            }
            _ => Ok(None),
        }
    }
}
