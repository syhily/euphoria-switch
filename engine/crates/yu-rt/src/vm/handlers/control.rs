use super::helpers::*;
use super::*;
use crate::vm::LabelTarget;

impl Vm {
    pub(super) fn op_gosub(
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

    pub(super) fn op_return(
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

    pub(super) fn op_go(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let Some(label) = self.label_from_window_opt(st, cmd, 0, true)? else {
            return Ok(StepOutcome::Continue);
        };
        self.go_to_target(st, label, cmd.pc)?;
        Ok(StepOutcome::Continue)
    }

    fn go_to_target(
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

    pub(super) fn eval_condition(
        &mut self,
        st: &mut ExecState,
        w: &CmdWindow,
    ) -> Result<bool, VmError> {
        match self.eval_window(st, w) {
            Ok(v) => Ok(v.truthy()?),
            Err(d) => {
                let recoverable = matches!(
                    d.severity,
                    yu_log::Severity::Unimplemented | yu_log::Severity::Recoverable
                );
                if !recoverable {
                    return Err(d.into());
                }
                self.report(d);
                Ok(false)
            }
        }
    }

    pub(super) fn op_if(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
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

    pub(super) fn op_else(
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

    pub(super) fn op_ifblend(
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

    pub(super) fn op_ifend(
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

    pub(super) fn op_ifbreak(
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

    pub(super) fn op_ifcontinue(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let lv = self.level_param(st, cmd)?;
        self.if_break_to(st, cmd, lv, true)
    }

    pub(super) fn if_break_to(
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

    pub(super) fn op_loop(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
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

    pub(super) fn op_loopend(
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

    pub(super) fn op_loopbreak(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let lv = self.level_param(st, cmd)?;
        self.loop_jump(st, cmd, lv, false)
    }

    pub(super) fn op_loopcontinue(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let lv = self.level_param(st, cmd)?;
        self.loop_jump(st, cmd, lv, true)
    }

    pub(super) fn loop_jump(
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

    /// `0x44e460`: a `FRAME`/`TIME` value of zero — or a keyword that is not given — is no
    /// wait at all; the handler returns 0 and the task goes on in the same tick. A non-zero
    /// `FRAME` stores its low 32 bits in the counter and yields, a non-zero `TIME` stores
    /// `timeGetTime() + t` as the deadline and yields (`p0_arg_range_vectors.json` `commands`).
    pub(super) fn op_wait(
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

    pub(super) fn op_fps(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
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

    pub(super) fn op_end(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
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

    pub(super) fn level_param(&mut self, st: &ExecState, cmd: &Cmd) -> Result<usize, VmError> {
        match cmd.windows.first() {
            Some(w) if !w.payload.is_empty() => {
                let v = self.eval_window(st, w)?;
                Ok(v.as_int().unwrap_or(1).max(0) as usize)
            }
            _ => Ok(1),
        }
    }

    pub(crate) fn label_from_window(
        &mut self,
        st: &ExecState,
        cmd: &Cmd,
        index: usize,
    ) -> Result<crate::vm::LabelTarget, VmError> {
        match self.label_from_window_opt(st, cmd, index, false)? {
            Some(target) => Ok(target),
            None => Err(diag::fatal(
                code::rt::LABEL,
                Boundary::Script,
                "label does not exist: (empty label)".to_string(),
            )
            .into()),
        }
    }

    pub(crate) fn label_from_window_opt(
        &mut self,
        st: &ExecState,
        cmd: &Cmd,
        index: usize,
        empty_ok: bool,
    ) -> Result<Option<crate::vm::LabelTarget>, VmError> {
        let w = cmd
            .windows
            .get(index)
            .ok_or_else(|| windows_error(cmd, "missing the label window"))?;

        if let Some(target) = w.label {
            return Ok(Some(target));
        }
        let constant = w.label_const;
        let site = (st.script_id, cmd.pc);
        if constant {
            if let Some(hit) = self.label_cache.get(&site) {
                return Ok(Some(*hit));
            }
        }
        let value = self.eval_window(st, w)?;
        let Value::Str(name) = value else {
            return Err(diag::fatal(
                code::rt::VAR_TYPE,
                Boundary::Script,
                format!("label arguments must be strings; got {}", value.type_name()),
            )
            .into());
        };
        if name.is_empty() {
            return if empty_ok {
                Ok(None)
            } else {
                Err(diag::fatal(
                    code::rt::LABEL,
                    Boundary::Script,
                    "label does not exist: (empty label)".to_string(),
                )
                .into())
            };
        }
        let label = self.find_label_target(&name).ok_or_else(|| {
            let d = diag::fatal(
                code::rt::LABEL,
                Boundary::Script,
                format!("label does not exist: {}", cp932_lossy(&name)),
            );
            VmError::Fatal(d)
        })?;
        let target = label;
        if constant {
            self.label_cache.insert(site, target);
        }
        Ok(Some(target))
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

/// 0.474 `IFBREAK` (`0x43e8c0`) / `IFCONTINUE` (`0x43e948`): jump to the ENDIF / IF pc of the
/// `lv`-th IF from the top, keep that frame (`IFBREAK`) or drop it too (`IFCONTINUE`, depth
/// `d - 1`), and reset the LOOP depth to the target's entry snapshot. `None` = `lv` exceeds the
/// current depth.
pub(super) fn apply_if_break(st: &mut ExecState, lv: usize, cont: bool) -> Option<u32> {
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

/// The `0x44e460` return value: -1 (yield) with the stored counter/deadline, or 0 (continue).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WaitOutcome {
    Continue,
    Frames(u32),
    Deadline(u32),
}

fn wait_outcome(frames: Option<i64>, time: Option<i64>) -> WaitOutcome {
    if frames.unwrap_or(0) != 0 {
        WaitOutcome::Frames(frames.unwrap_or(0) as u32)
    } else if time.unwrap_or(0) != 0 {
        WaitOutcome::Deadline(time.unwrap_or(0) as u32)
    } else {
        WaitOutcome::Continue
    }
}

#[cfg(test)]
mod if_break_tests {
    use super::*;

    fn frame(entry_pc: u32, end_pc: u32, loop_depth: usize) -> IfFrame {
        IfFrame {
            entry_pc,
            end_pc,
            base_a: 0,
            loop_depth,
        }
    }

    fn loop_frame(if_depth: usize) -> LoopFrame {
        LoopFrame {
            body_pc: 0,
            end_pc: 0,
            limit: -1,
            counter: 1,
            if_depth,
            base_a: 0,
        }
    }

    /// `flow_command_vectors_game.json` against the SDK run: LOOP limits (3 / 0 / −2),
    /// IFBREAK / IFCONTINUE (`n = 2` / `n = 0`), LOOPBREAK / LOOPCONTINUE, WAIT frame / zero /
    /// time, GO within and across scripts, GOSUB with and without typed parameters, RETURN's
    /// RINT and TASK creation are identical on the game build (every handler through the command
    /// table; the ctx stack offsets are their own twins).
    #[test]
    fn flow_command_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../../../reverse/evidence/flow_command_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../../../reverse/evidence/flow_command_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../../../reverse/evidence/flow_command_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "20");
        let check = rows(include_str!(
            "../../../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        for (twin, cmd) in [
            ("loop", "41"),
            ("ifbreak", "32"),
            ("ifcontinue", "33"),
            ("loopbreak", "42"),
            ("loopcontinue", "43"),
            ("wait", "86"),
            ("go", "28"),
            ("gosub", "29"),
            ("return", "62"),
            ("task", "77"),
        ] {
            assert_eq!(
                get(&diff, &format!("twins.{twin}")),
                get(&check, &format!("handlers.{cmd}.game")),
                "{twin}"
            );
        }
    }

    /// `reverse/evidence/flow_command_vectors.json` `ifbreak_*` / `ifcontinue_*` (real
    /// handlers `0x43e8c0` / `0x43e948`): with IF depth 3, loop depth 7 and IF #1 carrying pc
    /// 0x1111 / ENDIF 0x2222 / loop snapshot 5, `n = 2` targets IF #1 — IFBREAK jumps to its
    /// ENDIF keeping that frame (depth 2) and restores the loop snapshot; IFCONTINUE jumps to
    /// the IF's own pc for re-entry and pops it (depth 1). `n = 0` changes nothing; a level
    /// beyond the stack is rejected.
    #[test]
    fn if_break_and_continue_match_0474_flow_vectors() {
        use crate::test_evidence::{get, int, rows};
        let evidence = rows(include_str!(
            "../../../../../../reverse/evidence/flow_command_vectors.flat.tsv"
        ));
        let entry = int(get(&evidence, "loop_3.body")) as u32;
        assert_eq!(entry, 257, "the loop body pc of the LOOP vectors (sanity)");
        // The harness layout: IF #0 and #2 are zero frames; IF #1 is the target.
        let scene = || {
            let mut st = ExecState::new(0, 0x100);
            for d in 0..3 {
                st.if_stack.push(if d == 1 {
                    frame(0x1111, 0x2222, 5)
                } else {
                    frame(0, 0, 0)
                });
            }
            for _ in 0..7 {
                st.loops.push(loop_frame(3));
            }
            st
        };
        for (key, cont) in [("ifbreak_n2", false), ("ifcontinue_n2", true)] {
            let mut st = scene();
            let pc = apply_if_break(&mut st, 2, cont).expect("a jump");
            assert_eq!(
                u64::from(pc),
                int(get(&evidence, &format!("{key}.pc"))) as u64,
                "{key} pc"
            );
            assert_eq!(
                st.if_stack.len(),
                int(get(&evidence, &format!("{key}.if_depth"))) as usize,
                "{key} IF depth"
            );
            assert_eq!(
                st.loops.len(),
                int(get(&evidence, &format!("{key}.loop_depth"))) as usize,
                "{key} loop depth"
            );
            if !cont {
                assert_eq!(st.base_a, 2, "IFBREAK keeps the target frame for its IFEND");
            }
        }
        for (key, cont) in [("ifbreak_n0", false), ("ifcontinue_n0", true)] {
            let mut st = ExecState::new(0, 0x100);
            for _ in 0..3 {
                st.if_stack.push(frame(1, 2, 0));
            }
            assert_eq!(
                apply_if_break(&mut st, 0, cont),
                None,
                "{key}: n = 0 is a no-op"
            );
            assert_eq!(
                st.pc,
                int(get(&evidence, &format!("{key}.pc"))) as u32,
                "{key} pc"
            );
            assert_eq!(
                st.if_stack.len(),
                int(get(&evidence, &format!("{key}.if_depth"))) as usize,
                "{key} IF depth"
            );
            assert_eq!(
                st.loops.len(),
                int(get(&evidence, &format!("{key}.loop_depth"))) as usize,
                "{key} loop depth"
            );
            assert_eq!(
                apply_if_break(&mut st, 4, false),
                None,
                "a level beyond the stack is rejected"
            );
            assert_eq!(st.if_stack.len(), 3);
        }
    }

    /// `p0_arg_range_vectors_game.json` against the SDK run: the decoder's keyword range kinds
    /// (1–28 on both sides of every bound, through WAIT/DIALOG/SOUND/VARACT/FPS/FONT/LOAD/SAVE/
    /// MOUSE/WINDOW) and the float-typed integer keywords of `CG` are identical on the game build
    /// (decoder `0x41ff31 -> 0x420415`; the 2014 image struct moves X/Y to `+0x68/+0x70` and the
    /// pending alpha to `+0x8c`, which the probe reads). Every twin is the address check's
    /// handler-table entry.
    #[test]
    fn arg_range_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../../../reverse/evidence/p0_arg_range_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../../../reverse/evidence/p0_arg_range_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../../../reverse/evidence/p0_arg_range_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "2");
        let check = rows(include_str!(
            "../../../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        for (twin, cmd) in [
            ("cg", "1"),
            ("wait", "86"),
            ("dialog", "10"),
            ("sound", "72"),
            ("varact", "84"),
            ("fps", "23"),
            ("font", "21"),
            ("load", "40"),
            ("save", "69"),
            ("mouse", "55"),
            ("window", "87"),
        ] {
            assert_eq!(
                get(&diff, &format!("twins.{twin}")),
                get(&check, &format!("handlers.{cmd}.game")),
                "{twin}"
            );
        }
    }

    /// `p0_arg_range_vectors.json` `commands.WAIT FRAME=…` (real handler `0x44e460`): the return
    /// value is 0 for `FRAME=0` (continue) and 0xffffffff (yield) for any non-zero frame count.
    /// `FRAME=-1` raises the decoder range error `0x18a92`, which the port does not enforce
    /// (RE-EUPHORIA.md §4.1): it is a negative counter there.
    #[test]
    fn wait_outcome_matches_the_0474_handler_returns() {
        use crate::test_evidence::{get, int, rows};
        let evidence = rows(include_str!(
            "../../../../../../reverse/evidence/p0_arg_range_vectors.flat.tsv"
        ));
        for label in ["WAIT FRAME=0", "WAIT FRAME=3", "WAIT FRAME=2147483647"] {
            let base = format!("commands.{label}");
            let ret = int(get(&evidence, &format!("{base}.ret")));
            let frames: i64 = label
                .rsplit('=')
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let outcome = wait_outcome(Some(frames), None);
            assert!(
                matches!(outcome, WaitOutcome::Continue) == (ret == 0),
                "{label}: ret {ret:#x} vs {outcome:?}"
            );
            if let WaitOutcome::Frames(n) = outcome {
                assert_eq!(i64::from(n), frames, "{label}: the counter stores FRAME");
            }
        }
        assert_eq!(
            get(&evidence, "commands.WAIT FRAME=-1.errors")
                .trim()
                .trim_matches(['[', ']'])
                .trim_matches('"'),
            "0x18a92",
            "the decoder rejects a negative FRAME"
        );
        assert_eq!(wait_outcome(None, None), WaitOutcome::Continue, "bare WAIT");
        assert_eq!(wait_outcome(Some(0), Some(0)), WaitOutcome::Continue);
        assert_eq!(wait_outcome(None, Some(5)), WaitOutcome::Deadline(5));
        assert_eq!(
            wait_outcome(Some(2), Some(5)),
            WaitOutcome::Frames(2),
            "FRAME wins"
        );
        assert_eq!(
            wait_outcome(Some(0x1_0000_0003), None),
            WaitOutcome::Frames(3),
            "the counter keeps the low 32 bits"
        );
    }
}
