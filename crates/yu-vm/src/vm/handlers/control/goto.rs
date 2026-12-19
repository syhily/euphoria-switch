use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::event::JumpKind;
use yu_model::event::VmEvent;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::LabelTarget;
use crate::vm::Vm;
use crate::vm::VmError;
use crate::vm::handlers::NEST_LIMIT;

impl Vm {
    pub(crate) fn op_go(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let Some(label) = self.label_from_window_opt(st, cmd, 0, true)? else {
            return Ok(StepOutcome::Continue);
        };
        self.go_to_target(st, label, cmd.pc)?;
        Ok(StepOutcome::Continue)
    }
    pub(super) fn go_to_target(&mut self, st: &mut ExecState, label: LabelTarget, from_pc: u32) -> Result<(), VmError> {
        let (frame_if_depth, frame_loop_depth) = st.frames.last().map(|f| (f.if_depth, f.loop_depth)).unwrap_or((0, 0));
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
        self.jump_to(st, label.script_id, label.pc, if_depth as u8, JumpKind::Go, from_pc)?;
        Ok(())
    }

    pub(crate) fn level_param(&mut self, st: &ExecState, cmd: &Cmd) -> Result<usize, VmError> {
        match cmd.windows.first() {
            Some(w) if !w.payload.is_empty() => {
                let v = self.eval_window(st, w)?;
                Ok(v.as_int().unwrap_or(1).max(0) as usize)
            }
            _ => Ok(1),
        }
    }

    pub(crate) fn jump_to(
        &mut self,
        st: &mut ExecState,
        to_script: u32,
        to_pc: u32,
        base_a: u8,
        kind: JumpKind,
        from_pc: u32,
    ) -> Result<(), VmError> {
        self.ensure_script(to_script)?;
        let script = self.tables.script(to_script).ok_or_else(|| {
            diag::fatal(
                code::rt::INTERNAL,
                Boundary::Script,
                format!("script {to_script} was just loaded but is unavailable"),
            )
        })?;
        if to_pc as usize >= script.group_count() {
            return Err(diag::fatal(
                code::rt::LABEL,
                Boundary::Script,
                format!(
                    "jump target s{to_script} pc={to_pc} exceeds the script's {} groups",
                    script.group_count()
                ),
            )
            .into());
        }
        if self.record_events {
            self.emit_flow(VmEvent::Jump {
                frame: self.frame(),
                script: st.script_id,
                pc: from_pc,
                to_pc,
                to_script,
                kind,
            });
        }
        st.script_id = to_script;
        st.pc = to_pc;
        st.base_a = base_a;
        Ok(())
    }
}
