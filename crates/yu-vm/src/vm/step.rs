use std::time::Instant;

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_model::code;
use yu_model::diag;
use yu_model::input::InputTimeline;

use crate::task::ChainReport;
use crate::task::StepOutcome;
use crate::task::TaskNode;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;
use crate::vm::plan::Op;

impl Vm {
    pub fn tick(&mut self, timeline: &InputTimeline) -> ChainReport {
        let next_frame = self.scheduler.frame().wrapping_add(1);
        self.input.advance(next_frame, timeline);
        self.frame = next_frame;
        let now = self.now_ms;
        if let Some(host) = self.sound_host.as_mut() {
            host.advance(now);
        }
        let mut sched = std::mem::take(&mut self.scheduler);
        let report = sched.tick_frame(self, now);
        self.scheduler = sched;

        let step = 1000u32.checked_div(self.fps).unwrap_or(self.frame_ms);

        self.now_ms = self.now_ms.wrapping_add(step);
        report
    }

    pub fn tick_at(&mut self, now_ms: u32, timeline: &InputTimeline) -> ChainReport {
        let next_frame = self.scheduler.frame().wrapping_add(1);
        self.input.advance(next_frame, timeline);
        self.now_ms = now_ms;
        if let Some(host) = self.sound_host.as_mut() {
            host.advance(now_ms);
        }

        if self.scheduler.text_waiting() {
            let (click, skip) = self.text_advance_buttons();
            if let Some(bad) = self
                .text
                .advance_reveal(now_ms, yu_model::text::RevealInput { click, skip })
            {
                self.report(diag::recoverable(
                    code::rt::TEXT_FLAG,
                    Boundary::Script,
                    format!(
                        "`_TEXT_FLAG` contains an unknown control byte 0x{bad:02x};\
                         the official text layout reports an unknown control byte error and stops the layout"
                    ),
                ));
            }
        }
        let mut sched = std::mem::take(&mut self.scheduler);
        let report = sched.tick_frame(self, now_ms);
        self.scheduler = sched;
        report
    }
}

impl Vm {
    #[inline(always)]
    pub(super) fn step_one_fast(&mut self, st: &mut ExecState, task: &mut TaskNode) -> Result<StepOutcome, VmError> {
        if self.command_limit.is_some_and(|limit| self.command_hits.total >= limit) {
            return Ok(if self.exact_command_stop {
                StepOutcome::Yield
            } else {
                StepOutcome::ExitProgram { restart: false }
            });
        }
        let script_id = st.script_id;
        let pc = st.pc;
        let entry = match self.op_at_fast(script_id, pc) {
            Some(op) => op,
            None => self.op_at(script_id, pc)?,
        };
        let before = self.command_hits.total;
        st.pc = pc.wrapping_add(1);
        match self.run_op(st, script_id, pc, entry)? {
            Some(outcome) => {
                self.record_planned(script_id, entry.opcode, before);
                Ok(outcome)
            }
            None => {
                self.cur_script = script_id;
                self.cur_pc = pc;
                #[cfg(yu_aot)]
                if let Some(run) = self.bound_runtime(script_id, entry.opcode) {
                    let cmd = self.command(script_id, pc)?;
                    self.aot_stats.runtime += 1;
                    self.record_command(st, &cmd, Vec::new());
                    let result = run(self, st, task, &cmd);
                    self.restore_cmd(script_id, pc, cmd);
                    return result;
                }
                self.step_generic(st, task, (script_id, pc))
            }
        }
    }

    #[inline(always)]
    pub(super) fn record_planned(&mut self, script_id: u32, opcode: u8, before: u64) {
        self.command_hits.add(opcode, 1);
        let n = self.command_hits.total - before;
        if self.compiled[script_id as usize]
            .as_ref()
            .is_some_and(|s| s.from_archive)
        {
            self.aot_stats.archived += n;
        } else {
            self.aot_stats.unbound += n;
        }
    }

    pub(super) fn step_one(&mut self, st: &mut ExecState, task: &mut TaskNode) -> Result<StepOutcome, VmError> {
        if self.command_limit.is_some_and(|limit| self.command_hits.total >= limit) {
            return Ok(if self.exact_command_stop {
                StepOutcome::Yield
            } else {
                StepOutcome::ExitProgram { restart: false }
            });
        }
        let site = (st.script_id, st.pc);
        let entry = self.op_at(site.0, site.1)?;

        self.cur_script = site.0;
        self.cur_pc = site.1;

        st.pc = st.pc.wrapping_add(1);

        let rate = self.prof.sample;
        let sample = self.prof.commands && self.prof.calls.is_multiple_of(rate);
        self.prof.calls = self.prof.calls.wrapping_add(1);
        let opcode = usize::from(entry.opcode);
        if self.prof.commands {
            if let Some(slot) = self.prof.hits.get_mut(opcode) {
                *slot = slot.saturating_add(1);
            }
            if sample {
                *self.prof.sites.entry((entry.opcode, site.0, site.1)).or_insert(0) += 1;
            }
        }
        let profile_started = sample.then(Instant::now);

        let out = if self.record_events || self.unfused || self.record_command_state {
            self.step_generic(st, task, site)
        } else {
            let before = self.command_hits.total;
            match self.run_op(st, site.0, site.1, entry)? {
                Some(outcome) => {
                    self.record_planned(site.0, entry.opcode, before);
                    Ok(outcome)
                }
                None => self.step_generic(st, task, site),
            }
        };

        if let Some(started) = profile_started {
            let ns = u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX);
            if let Some(slot) = self.prof.ns.get_mut(opcode) {
                *slot = slot.saturating_add(ns.saturating_mul(rate));
            }
        }
        out
    }

    pub(super) fn step_generic(
        &mut self,
        st: &mut ExecState,
        task: &mut TaskNode,
        site: (u32, u32),
    ) -> Result<StepOutcome, VmError> {
        let owned = self.command(site.0, site.1)?;
        self.aot_stats.generic += 1;
        let out = self.dispatch(st, task, &owned);
        self.restore_cmd(site.0, site.1, owned);
        out
    }

    #[inline]
    pub(super) fn op_at_fast(&self, script_id: u32, pc: u32) -> Option<Op> {
        let table = self.compiled.get(script_id as usize)?.as_ref()?;
        table.ops.get(pc as usize).copied()
    }

    pub(super) fn op_at(&mut self, script_id: u32, pc: u32) -> Result<Op, Diag> {
        let index = script_id as usize;
        if self.compiled.get(index).is_none_or(Option::is_none) {
            self.ensure_script(script_id)?;
        }
        let table = self.compiled[index].as_ref().expect("script compiled above");
        match table.ops.get(pc as usize) {
            Some(op) => Ok(*op),
            None => Err(diag::fatal(
                code::rt::SCRIPT_ERROR,
                Boundary::Script,
                format!(
                    "s{script_id} pc={pc} out of range (script has {} groups)",
                    table.ops.len()
                ),
            )),
        }
    }

    pub(super) fn command(&mut self, script_id: u32, pc: u32) -> Result<Box<Cmd>, Diag> {
        let index = script_id as usize;
        if self.compiled.get(index).is_none_or(Option::is_none) {
            self.ensure_script(script_id)?;
        }
        let table = self.compiled[index].as_mut().expect("script compiled above");
        if let Some(cmd) = table.cmds.get_mut(pc as usize).and_then(Option::take) {
            return Ok(cmd);
        }
        if let Some(diag) = table.failed.get(&pc) {
            return Err(diag.clone());
        }
        let mut cmd = Box::new(Cmd::default());
        match self.fill_cmd(script_id, pc, &mut cmd) {
            Ok(()) => Ok(cmd),
            Err(diag) => {
                if let Some(table) = self.compiled.get_mut(index).and_then(Option::as_mut) {
                    table.failed.insert(pc, diag.clone());
                }
                Err(diag)
            }
        }
    }

    pub(super) fn restore_cmd(&mut self, script_id: u32, pc: u32, cmd: Box<Cmd>) {
        if let Some(Some(table)) = self.compiled.get_mut(script_id as usize)
            && let Some(slot) = table.cmds.get_mut(pc as usize)
            && slot.is_none()
        {
            *slot = Some(cmd);
        }
    }
}
