use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;

impl Vm {
    pub(crate) fn op_wait(
        &mut self,
        st: &ExecState,
        task: &mut crate::task::TaskNode,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let mut frames: Option<i64> = None;
        let mut time: Option<i64> = None;
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let v = self.eval_window(st, w)?;
            let n = v.as_int().ok_or_else(|| {
                diag::fatal(
                    code::rt::VAR_TYPE,
                    Boundary::Script,
                    format!("WAIT arguments must be integers; got {}", v.type_name()),
                )
            })?;
            match w.rec.kind {
                0 => frames = Some(n),
                1 => time = Some(n),
                other => {
                    return Err(diag::fatal(
                        code::rt::CMD_SLOT,
                        Boundary::Script,
                        format!("WAIT undeclared argument ordinal {other} (the project's ysc has only FRAME/TIME)"),
                    )
                    .into());
                }
            }
        }
        match wait_outcome(frames, time) {
            WaitOutcome::Continue => Ok(StepOutcome::Continue),
            WaitOutcome::Frames(n) => {
                task.wait_frames = n;
                Ok(StepOutcome::Yield)
            }
            WaitOutcome::Deadline(ms) => {
                task.deadline_ms = Some(self.clock.logical_now_ms().wrapping_add(ms));
                Ok(StepOutcome::Yield)
            }
        }
    }

    pub(crate) fn op_fps(&mut self, st: &ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let mut fps = self.clock.fps();
        let mut skip = self.clock.fps_skip();
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let v = self.eval_window(st, w)?;
            let n = v.as_int().unwrap_or(0);
            match w.rec.kind {
                0 => {
                    if !(1..=256).contains(&n) {
                        return Err(diag::fatal(
                            code::rt::CMD_SLOT,
                            Boundary::Script,
                            format!("FPS[SET={n}] outside the manual's 1..256"),
                        )
                        .into());
                    }
                    fps = n as u32;
                }
                1 => skip = n != 0,
                other => {
                    return Err(diag::fatal(
                        code::rt::CMD_SLOT,
                        Boundary::Script,
                        format!("FPS undeclared argument ordinal {other}"),
                    )
                    .into());
                }
            }
        }
        self.clock.set_fps(fps, skip);
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn op_end(&mut self, st: &ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let mut restart = false;
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let v = self.eval_window(st, w)?;
            if w.rec.kind == 0 {
                restart = (v.as_int().unwrap_or(0) as u8) != 0;
            }
        }
        Ok(StepOutcome::ExitProgram { restart })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitOutcome {
    Continue,
    Frames(u32),
    Deadline(u32),
}

pub fn wait_outcome(frames: Option<i64>, time: Option<i64>) -> WaitOutcome {
    if frames.unwrap_or(0) != 0 {
        WaitOutcome::Frames(frames.unwrap_or(0) as u32)
    } else if time.unwrap_or(0) != 0 {
        WaitOutcome::Deadline(time.unwrap_or(0) as u32)
    } else {
        WaitOutcome::Continue
    }
}
