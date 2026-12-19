use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;

use crate::task::StepOutcome;
use crate::vm::ExecState;
use crate::vm::IfFrame;
use crate::vm::LoopFrame;
use crate::vm::Vm;
use crate::vm::VmError;
use crate::vm::handlers::NEST_LIMIT;
use crate::vm::plan::Op;
use crate::vm::plan::Plan;
use crate::vm::plan::enter_loop;
use crate::vm::plan::run::skip_fused_if_end;

impl Vm {
    #[inline(always)]
    pub(crate) fn run_op(
        &mut self,
        st: &mut ExecState,
        script_id: u32,
        pc: u32,
        op: Op,
    ) -> Result<Option<StepOutcome>, VmError> {
        match op.plan {
            Plan::Generic => Ok(None),
            Plan::Noop => Ok(Some(StepOutcome::Continue)),
            Plan::IfEnd => {
                if st.if_stack.pop().is_none() {
                    return Err(diag::fatal(
                        code::rt::CMD_WINDOWS,
                        Boundary::Script,
                        format!("IFEND without a matching IF (s{script_id} pc={pc})"),
                    )
                    .into());
                }
                st.base_a = st.if_stack.len() as u8;
                Ok(Some(StepOutcome::Continue))
            }
            Plan::IfBlend => {
                let top = *st.if_stack.last().ok_or_else(|| {
                    diag::fatal(code::rt::CMD_WINDOWS, Boundary::Script, "IFBLEND without a matching IF")
                })?;
                st.pc = top.end_pc;
                Ok(Some(StepOutcome::Continue))
            }
            Plan::LoopEnd => {
                let Some(top) = st.loops.last().copied() else {
                    return Err(diag::fatal(
                        code::rt::CMD_WINDOWS,
                        Boundary::Script,
                        format!("LOOPEND without a matching LOOP (s{script_id} pc={pc})"),
                    )
                    .into());
                };
                let counter = top.counter + 1;
                if crate::vm::loop_continues(top.limit, counter) {
                    if let Some(f) = st.loops.last_mut() {
                        f.counter = counter;
                    }
                    if st.if_stack.len() > top.if_depth {
                        st.if_stack.truncate(top.if_depth);
                    }
                    st.base_a = top.base_a;
                    st.pc = top.body_pc;
                } else {
                    st.loops.pop();
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::ElseAlways => {
                if st.if_stack.is_empty() {
                    return Err(diag::fatal(
                        code::rt::CMD_WINDOWS,
                        Boundary::Script,
                        "ELSE without a matching IF (engine-family error)",
                    )
                    .into());
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::If {
                cond,
                else_pc,
                end_pc,
                fused_end_opcode,
            } => {
                let Some(truthy) = self.eval_expr_ref(st, script_id, cond).map(|v| v != 0) else {
                    return Ok(None);
                };
                if !truthy
                    && skip_fused_if_end(
                        st,
                        &mut self.command_hits,
                        &mut self.fused_commands,
                        end_pc,
                        fused_end_opcode,
                    )
                {
                    return Ok(Some(StepOutcome::Continue));
                }
                if st.if_stack.len() >= NEST_LIMIT {
                    return Err(crate::task::nesting_error("IF", st.if_stack.len(), NEST_LIMIT).into());
                }
                st.if_stack.push(IfFrame {
                    entry_pc: pc,
                    end_pc,
                    base_a: st.base_a,
                    loop_depth: st.loops.len(),
                });
                st.base_a = st.if_stack.len() as u8;
                if truthy {
                    return Ok(Some(StepOutcome::Continue));
                }
                let to = if else_pc != 0 { else_pc } else { end_pc };
                if to == 0 {
                    return Err(diag::fatal(
                        code::rt::CMD_WINDOWS,
                        Boundary::Script,
                        "the IF false-branch target is 0 (neither an ELSE target nor an exit was given)",
                    )
                    .into());
                }
                st.pc = to;
                Ok(Some(StepOutcome::Continue))
            }
            Plan::ElseCond { cond, next_pc } => {
                let top = *st.if_stack.last().ok_or_else(|| {
                    diag::fatal(
                        code::rt::CMD_WINDOWS,
                        Boundary::Script,
                        "ELSE without a matching IF (engine-family error)",
                    )
                })?;
                let Some(truthy) = self.eval_expr_ref(st, script_id, cond).map(|v| v != 0) else {
                    return Ok(None);
                };
                if !truthy {
                    st.pc = if next_pc != 0 { next_pc } else { top.end_pc };
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::LoopInf { end_pc } => {
                if st.loops.len() >= NEST_LIMIT {
                    return Err(crate::task::nesting_error("LOOP", st.loops.len(), NEST_LIMIT).into());
                }
                st.loops.push(LoopFrame {
                    body_pc: pc + 1,
                    end_pc,
                    limit: -1,
                    counter: 1,
                    if_depth: st.if_stack.len(),
                    base_a: st.base_a,
                });
                Ok(Some(StepOutcome::Continue))
            }
            Plan::Loop { limit, end_pc } => {
                let Some(limit) = self.eval_expr_ref(st, script_id, limit) else {
                    return Ok(None);
                };
                enter_loop(st, pc, end_pc, limit)
            }
            Plan::LetScalar {
                var,
                op: compound_op,
                value,
            } => {
                let Some(v) = self.eval_expr_ref(st, script_id, value) else {
                    return Ok(None);
                };
                if !self.store.write_scalar_int_op(var, compound_op, v) {
                    return Ok(None);
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::DeclareInt { var, init } => {
                let Some(v) = self.eval_expr_ref(st, script_id, init) else {
                    return Ok(None);
                };
                self.store.reset_scalar_int(var, v);
                Ok(Some(StepOutcome::Continue))
            }
            _ => self.run_complex_op(st, script_id, pc, op),
        }
    }
}
