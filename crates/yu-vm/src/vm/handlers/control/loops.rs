use yu_diag::Boundary;

use crate::code;
use crate::diag;
use crate::event::JumpKind;
use crate::event::VmEvent;
use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::LoopFrame;
use crate::vm::Vm;
use crate::vm::VmError;
use crate::vm::handlers::NEST_LIMIT;
use crate::vm::handlers::helpers::windows_error;
impl Vm {
    pub(crate) fn op_loop(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        if cmd.windows.len() < 2 {
            return Err(windows_error(cmd, "LOOP needs 2 windows (SET / LOOPEND target)").into());
        }
        if st.loops.len() >= NEST_LIMIT {
            return Err(crate::task::nesting_error("LOOP", st.loops.len(), NEST_LIMIT).into());
        }

        let limit = if cmd.windows[0].payload.is_empty() {
            -1
        } else {
            crate::vm::canonical_loop_limit(self.eval_window_int(st, &cmd.windows[0])?)
        };
        let end_pc = cmd.windows[1].rec.length;
        st.loops.push(LoopFrame {
            body_pc: cmd.pc + 1,
            end_pc,
            limit,
            counter: 1,
            if_depth: st.if_stack.len(),
            base_a: st.base_a,
        });
        if limit == 0 {
            st.pc = end_pc;
        }
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn loop_jump(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
        lv: usize,
        cont: bool,
    ) -> Result<StepOutcome, VmError> {
        if lv == 0 {
            return Ok(StepOutcome::Continue);
        }
        if st.loops.len() < lv {
            return Err(diag::fatal(
                code::rt::CMD_WINDOWS,
                Boundary::Script,
                format!(
                    "{} level {lv} out of range (LOOP depth {})",
                    if cont { "LOOPCONTINUE" } else { "LOOPBREAK" },
                    st.loops.len()
                ),
            )
            .into());
        }
        let keep = st.loops.len() - lv;
        let target = st.loops[keep];
        st.loops.truncate(keep + 1);
        if !cont {
            if let Some(f) = st.loops.last_mut() {
                f.limit = 0;
                f.counter = 0;
            }
        }

        if st.if_stack.len() > target.if_depth {
            st.if_stack.truncate(target.if_depth);
        }
        st.base_a = target.base_a;
        if self.record_events {
            self.emit_flow(VmEvent::Jump {
                frame: self.frame(),
                script: st.script_id,
                pc: cmd.pc,
                to_pc: target.end_pc,
                to_script: st.script_id,
                kind: if cont {
                    JumpKind::LoopContinue
                } else {
                    JumpKind::LoopBreak
                },
            });
        }
        st.pc = target.end_pc;
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn op_loopend(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let Some(top) = st.loops.last().copied() else {
            return Err(diag::fatal(
                code::rt::CMD_WINDOWS,
                Boundary::Script,
                format!("LOOPEND without a matching LOOP (s{} pc={})", st.script_id, cmd.pc),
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
            if self.record_events {
                self.emit_flow(VmEvent::Jump {
                    frame: self.frame(),
                    script: st.script_id,
                    pc: cmd.pc,
                    to_pc: top.body_pc,
                    to_script: st.script_id,
                    kind: JumpKind::LoopBack,
                });
            }
            st.pc = top.body_pc;
        } else {
            st.loops.pop();
        }
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn op_loopbreak(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let lv = self.level_param(st, cmd)?;
        self.loop_jump(st, cmd, lv, false)
    }

    pub(crate) fn op_loopcontinue(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let lv = self.level_param(st, cmd)?;
        self.loop_jump(st, cmd, lv, true)
    }
}
