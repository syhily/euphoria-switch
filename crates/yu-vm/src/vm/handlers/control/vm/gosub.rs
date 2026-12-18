use super::*;

impl Vm {
    pub(crate) fn op_gosub(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        if cmd.windows.is_empty() {
            return Err(windows_error(cmd, "at least one # label window is required").into());
        }
        let label = self.label_from_window(st, cmd, 0)?;

        if st.frames.len() > GOSUB_MAX_CALLS {
            return Err(
                crate::task::nesting_error("GOSUB", st.frames.len() - 1, GOSUB_MAX_CALLS).into(),
            );
        }
        let mut frame = st.alloc_frame(st.script_id, st.pc, st.base_a);
        let mut arg_ord = 0u32;
        for w in cmd.windows.iter().skip(1) {
            if w.rec.length == 0 {
                continue;
            }
            let (n, ty) = self.param_plan(cmd.opcode, w.rec.kind);
            let idx = checked_param_index(n, cmd.opcode, w.rec.kind, self, "GOSUB")?;
            let value = self.eval_window(st, w)?;

            let value = if cmd.call_translated {
                match self.translation.as_mut() {
                    Some(table) => table.translate_call_arg(st.script_id, cmd.pc, arg_ord, value),
                    None => value,
                }
            } else {
                value
            };
            arg_ord += 1;
            frame.set_arg(idx, ty.coerce(value));
        }

        frame.if_depth = st.if_stack.len();
        frame.loop_depth = st.loops.len();
        st.frames.push(frame);
        let from_pc = cmd.pc;

        let base_a = st.base_a;
        self.jump_to(
            st,
            label.script_id as u32,
            label.pc,
            base_a,
            JumpKind::Gosub,
            from_pc,
        )?;
        Ok(StepOutcome::Continue)
    }
}
