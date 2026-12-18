use super::*;

impl Vm {
    pub(crate) fn op_if(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        if cmd.windows.len() < 3 {
            return Err(
                windows_error(cmd, "IF needs 3 windows (condition / ELSE target / exit)").into(),
            );
        }
        if st.if_stack.len() >= NEST_LIMIT {
            return Err(crate::task::nesting_error("IF", st.if_stack.len(), NEST_LIMIT).into());
        }
        let end_pc = cmd.windows[2].rec.length;

        st.if_stack.push(IfFrame {
            entry_pc: cmd.pc,
            end_pc,
            base_a: st.base_a,

            loop_depth: st.loops.len(),
        });

        st.base_a = st.if_stack.len() as u8;

        let truthy = self.eval_condition(st, &cmd.windows[0])?;
        if truthy {
            return Ok(StepOutcome::Continue);
        }
        let else_pc = cmd.windows[1].rec.length;
        let to = if else_pc != 0 { else_pc } else { end_pc };
        if to == 0 {
            return Err(diag::fatal(
                code::rt::CMD_WINDOWS,
                Boundary::Script,
                "the IF false-branch target is 0 (neither an ELSE target nor an exit was given)",
            )
            .into());
        }
        if self.record_events {
            self.emit_flow(VmEvent::Jump {
                frame: self.frame(),
                script: st.script_id,
                pc: cmd.pc,
                to_pc: to,
                to_script: st.script_id,
                kind: JumpKind::IfFalse,
            });
        }
        st.pc = to;
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn if_break_to(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
        lv: usize,
        cont: bool,
    ) -> Result<StepOutcome, VmError> {
        if lv == 0 {
            return Ok(StepOutcome::Continue);
        }
        if st.if_stack.len() < lv {
            return Err(diag::fatal(
                code::rt::CMD_WINDOWS,
                Boundary::Script,
                format!(
                    "{} level {lv} out of range (IF depth {})",
                    if cont { "IFCONTINUE" } else { "IFBREAK" },
                    st.if_stack.len()
                ),
            )
            .into());
        }
        let Some(to) = apply_if_break(st, lv, cont) else {
            return Err(diag::fatal(
                code::rt::CMD_WINDOWS,
                Boundary::Script,
                format!(
                    "{} level {lv} out of range (IF depth {})",
                    if cont { "IFCONTINUE" } else { "IFBREAK" },
                    st.if_stack.len()
                ),
            )
            .into());
        };
        if self.record_events {
            self.emit_flow(VmEvent::Jump {
                frame: self.frame(),
                script: st.script_id,
                pc: cmd.pc,
                to_pc: to,
                to_script: st.script_id,
                kind: if cont {
                    JumpKind::IfContinue
                } else {
                    JumpKind::IfBreak
                },
            });
        }
        st.pc = to;
        Ok(StepOutcome::Continue)
    }
}
