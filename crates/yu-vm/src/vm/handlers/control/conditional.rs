use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::event::JumpKind;
use yu_model::event::VmEvent;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::CmdWindow;
use crate::vm::ExecState;
use crate::vm::IfFrame;
use crate::vm::Vm;
use crate::vm::VmError;
use crate::vm::handlers::NEST_LIMIT;
use crate::vm::handlers::helpers::windows_error;

impl Vm {
    pub(crate) fn op_if(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        if cmd.windows.len() < 3 {
            return Err(windows_error(cmd, "IF needs 3 windows (condition / ELSE target / exit)").into());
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
                kind: if cont { JumpKind::IfContinue } else { JumpKind::IfBreak },
            });
        }
        st.pc = to;
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn eval_condition(&mut self, st: &ExecState, w: &CmdWindow) -> Result<bool, VmError> {
        match self.eval_window(st, w) {
            Ok(v) => Ok(v.truthy()?),
            Err(d) => {
                let recoverable = matches!(
                    d.severity,
                    yu_diag::Severity::Unimplemented | yu_diag::Severity::Recoverable
                );
                if !recoverable {
                    return Err(d.into());
                }
                self.report(d);
                Ok(false)
            }
        }
    }

    pub(crate) fn op_else(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        if cmd.windows.is_empty() {
            return Ok(StepOutcome::Continue);
        }
        if cmd.windows.len() < 3 {
            return Err(windows_error(cmd, "ELSE's window count is neither 0 nor 3").into());
        }
        let top = *st.if_stack.last().ok_or_else(|| {
            diag::fatal(
                code::rt::CMD_WINDOWS,
                Boundary::Script,
                "ELSE without a matching IF (engine-family error)",
            )
        })?;

        let truthy = if cmd.windows[0].payload.is_empty() {
            true
        } else {
            self.eval_condition(st, &cmd.windows[0])?
        };
        if truthy {
            return Ok(StepOutcome::Continue);
        }
        let next = cmd.windows[1].rec.length;
        let to = if next != 0 { next } else { top.end_pc };
        if self.record_events {
            self.emit_flow(VmEvent::Jump {
                frame: self.frame(),
                script: st.script_id,
                pc: cmd.pc,
                to_pc: to,
                to_script: st.script_id,
                kind: JumpKind::Else,
            });
        }
        st.pc = to;
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn op_ifblend(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let top = *st
            .if_stack
            .last()
            .ok_or_else(|| diag::fatal(code::rt::CMD_WINDOWS, Boundary::Script, "IFBLEND without a matching IF"))?;
        if self.record_events {
            self.emit_flow(VmEvent::Jump {
                frame: self.frame(),
                script: st.script_id,
                pc: cmd.pc,
                to_pc: top.end_pc,
                to_script: st.script_id,
                kind: JumpKind::Else,
            });
        }
        st.pc = top.end_pc;
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn op_ifend(&self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        if st.if_stack.pop().is_none() {
            return Err(diag::fatal(
                code::rt::CMD_WINDOWS,
                Boundary::Script,
                format!("IFEND without a matching IF (s{} pc={})", st.script_id, cmd.pc),
            )
            .into());
        }

        st.base_a = st.if_stack.len() as u8;
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn op_ifbreak(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let lv = self.level_param(st, cmd)?;
        if lv == 0 {
            return Ok(StepOutcome::Continue);
        }
        self.if_break_to(st, cmd, lv, false)
    }

    pub(crate) fn op_ifcontinue(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let lv = self.level_param(st, cmd)?;
        self.if_break_to(st, cmd, lv, true)
    }
}

pub fn apply_if_break(st: &mut ExecState, lv: usize, cont: bool) -> Option<u32> {
    if lv == 0 || st.if_stack.len() < lv {
        return None;
    }
    let keep = st.if_stack.len() - lv;
    let target = st.if_stack[keep];
    let to = if cont { target.entry_pc } else { target.end_pc };
    st.if_stack.truncate(if cont { keep } else { keep + 1 });
    if st.loops.len() > target.loop_depth {
        st.loops.truncate(target.loop_depth);
    }
    st.base_a = st.if_stack.len() as u8;
    Some(to)
}
