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

        if sp_trace() {
            let name = cmd
                .windows
                .first()
                .and_then(|w| {
                    let start = w.payload.iter().position(|b| *b == b'"')?;
                    let rest = &w.payload[start + 1..];
                    let len = rest.iter().position(|b| *b == b'"')?;
                    Some(String::from_utf8_lossy(&rest[..len]).into_owned())
                })
                .unwrap_or_default();
            static SP_TRACE_N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = SP_TRACE_N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if n < 60 {
                eprintln!(
                    "[sp] s{} pc{} -> {} args={:?}",
                    st.script_id, cmd.pc, name, frame.args
                );
            }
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
