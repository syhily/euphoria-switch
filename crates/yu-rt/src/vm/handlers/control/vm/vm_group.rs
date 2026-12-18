use super::*;

impl Vm {
    pub(crate) fn op_return(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        if st.frames.len() <= 1 {
            return Ok(StepOutcome::Finish);
        }
        let mut rets: smallvec::SmallVec<[(usize, Value); 8]> = smallvec::SmallVec::new();
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }

            let (n, ty) = self.param_plan(cmd.opcode, w.rec.kind);
            let idx = checked_param_index(n, cmd.opcode, w.rec.kind, self, "RETURN")?;
            let value = self.eval_window(st, w)?;
            rets.push((idx, ty.coerce(value)));
        }
        let frame = st.frames.pop().expect("frame count > 1");
        let return_script = frame.return_script;
        let return_pc = frame.return_pc;
        let base_a = frame.base_a;

        st.if_stack.truncate(frame.if_depth);
        st.loops.truncate(frame.loop_depth);

        st.clear_caller_ret();
        if let Some(caller) = st.frames.last_mut() {
            for (idx, value) in rets {
                caller.set_ret(idx, value);
            }
        }
        st.recycle_frame(frame);
        let from_pc = cmd.pc;
        self.jump_to(
            st,
            return_script,
            return_pc,
            base_a,
            JumpKind::Return,
            from_pc,
        )?;
        Ok(StepOutcome::Continue)
    }

    pub fn call_task_at_label(&mut self, task_id: &str, name: &[u8]) -> Result<bool, VmError> {
        self.flush_exec_slot();
        let Some(target) = self.find_label_target(name) else {
            return Err(diag::fatal(
                code::rt::LABEL,
                Boundary::Script,
                format!(
                    "the host-called label does not exist: {}",
                    cp932_lossy(name)
                ),
            )
            .into());
        };
        let Some(mut st) = self.exec.remove(task_id) else {
            return Ok(false);
        };
        let from_pc = st.pc;
        let base_a = st.base_a;
        let result = (|| {
            if st.frames.len() > GOSUB_MAX_CALLS {
                return Err(crate::task::nesting_error(
                    "GOSUB",
                    st.frames.len() - 1,
                    GOSUB_MAX_CALLS,
                )
                .into());
            }
            let mut frame = st.alloc_frame(st.script_id, st.pc, st.base_a);
            frame.if_depth = st.if_stack.len();
            frame.loop_depth = st.loops.len();
            st.frames.push(frame);
            self.jump_to(
                &mut st,
                target.script_id,
                target.pc,
                base_a,
                JumpKind::Gosub,
                from_pc,
            )
        })();
        self.exec.insert(task_id.to_string(), st);
        result?;
        Ok(true)
    }

    pub(crate) fn eval_condition(
        &mut self,
        st: &mut ExecState,
        w: &CmdWindow,
    ) -> Result<bool, VmError> {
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

    pub(crate) fn op_else(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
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

    pub(crate) fn op_ifblend(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let top = *st.if_stack.last().ok_or_else(|| {
            diag::fatal(
                code::rt::CMD_WINDOWS,
                Boundary::Script,
                "IFBLEND without a matching IF",
            )
        })?;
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

    pub(crate) fn op_ifend(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        if st.if_stack.pop().is_none() {
            return Err(diag::fatal(
                code::rt::CMD_WINDOWS,
                Boundary::Script,
                format!(
                    "IFEND without a matching IF (s{} pc={})",
                    st.script_id, cmd.pc
                ),
            )
            .into());
        }

        st.base_a = st.if_stack.len() as u8;
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn op_ifbreak(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let lv = self.level_param(st, cmd)?;
        if lv == 0 {
            return Ok(StepOutcome::Continue);
        }
        self.if_break_to(st, cmd, lv, false)
    }

    pub(crate) fn op_ifcontinue(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let lv = self.level_param(st, cmd)?;
        self.if_break_to(st, cmd, lv, true)
    }

    pub(crate) fn op_loopend(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let Some(top) = st.loops.last().copied() else {
            return Err(diag::fatal(
                code::rt::CMD_WINDOWS,
                Boundary::Script,
                format!(
                    "LOOPEND without a matching LOOP (s{} pc={})",
                    st.script_id, cmd.pc
                ),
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

    pub(crate) fn op_loopbreak(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let lv = self.level_param(st, cmd)?;
        self.loop_jump(st, cmd, lv, false)
    }

    pub(crate) fn op_loopcontinue(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let lv = self.level_param(st, cmd)?;
        self.loop_jump(st, cmd, lv, true)
    }

    pub(crate) fn op_wait(
        &mut self,
        st: &mut ExecState,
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
                    .into())
                }
            }
        }
        match wait_outcome(frames, time) {
            WaitOutcome::Continue => Ok(StepOutcome::Continue),
            WaitOutcome::Frames(n) => {
                task.wait_frames = n;
                self.emit(VmEvent::Wait {
                    frame: self.frame(),
                    task: task.id.clone(),
                    frames: Some(n),
                    time_ms: None,
                });
                Ok(StepOutcome::Yield)
            }
            WaitOutcome::Deadline(ms) => {
                task.deadline_ms = Some(self.now_ms().wrapping_add(ms));
                self.emit(VmEvent::Wait {
                    frame: self.frame(),
                    task: task.id.clone(),
                    frames: frames.map(|f| f as u32),
                    time_ms: Some(ms),
                });
                Ok(StepOutcome::Yield)
            }
        }
    }

    pub(crate) fn op_fps(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let mut fps = self.fps();
        let mut skip = self.skip();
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
        self.set_fps(fps, skip);
        self.emit(VmEvent::Fps {
            frame: self.frame(),
            fps,
            skip,
        });
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn op_end(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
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
        self.emit(VmEvent::End {
            frame: self.frame(),
            restart,
        });
        let _ = st;
        Ok(StepOutcome::ExitProgram { restart })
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
