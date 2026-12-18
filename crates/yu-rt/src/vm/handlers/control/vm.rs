mod gosub;
mod if_group;
mod label;
mod loop_group;
mod vm_group;

use super::*;

impl Vm {
    pub(crate) fn op_go(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let Some(label) = self.label_from_window_opt(st, cmd, 0, true)? else {
            return Ok(StepOutcome::Continue);
        };
        self.go_to_target(st, label, cmd.pc)?;
        Ok(StepOutcome::Continue)
    }
    pub(super) fn go_to_target(
        &mut self,
        st: &mut ExecState,
        label: LabelTarget,
        from_pc: u32,
    ) -> Result<(), VmError> {
        let (frame_if_depth, frame_loop_depth) = st
            .frames
            .last()
            .map(|f| (f.if_depth, f.loop_depth))
            .unwrap_or((0, 0));
        let if_depth = usize::from(label.base_a) + frame_if_depth;
        let loop_depth = usize::from(label.base_b) + frame_loop_depth;
        if if_depth >= NEST_LIMIT {
            return Err(crate::task::nesting_error("GO", if_depth, NEST_LIMIT).into());
        }
        if loop_depth >= NEST_LIMIT {
            return Err(crate::task::nesting_error("GO", loop_depth, NEST_LIMIT).into());
        }

        if if_depth < st.if_stack.len() {
            st.if_stack.truncate(if_depth);
        }
        if loop_depth < st.loops.len() {
            st.loops.truncate(loop_depth);
        }
        self.jump_to(
            st,
            label.script_id,
            label.pc,
            if_depth as u8,
            JumpKind::Go,
            from_pc,
        )?;
        Ok(())
    }
}
