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
        self.inputs.input.advance(next_frame, timeline);
        self.clock.frame = next_frame;
        let now = self.clock.now_ms;
        if let Some(host) = self.hosts.sound_host.as_mut() {
            host.advance(now);
        }
        let mut sched = std::mem::take(&mut self.scheduler);
        let report = sched.tick_frame(self, now);
        self.scheduler = sched;

        let step = 1000u32.checked_div(self.clock.fps).unwrap_or(self.clock.frame_ms);

        self.clock.now_ms = self.clock.now_ms.wrapping_add(step);
        report
    }

    pub fn tick_at(&mut self, now_ms: u32, timeline: &InputTimeline) -> ChainReport {
        let next_frame = self.scheduler.frame().wrapping_add(1);
        self.inputs.input.advance(next_frame, timeline);
        self.note_screen_frame(next_frame);
        self.clock.now_ms = now_ms;
        if let Some(host) = self.hosts.sound_host.as_mut() {
            host.advance(now_ms);
        }

        if self.scheduler.text_waiting() {
            let (click, skip) = self.text_advance_buttons();
            if let Some(bad) = self
                .script_text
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
        let script_id = st.script_id;
        let pc = st.pc;
        self.note_screen_site(script_id, pc);
        let entry = match self.op_at_fast(script_id, pc) {
            Some(op) => op,
            None => self.op_at(script_id, pc)?,
        };
        st.pc = pc.wrapping_add(1);
        match self.run_op(st, script_id, pc, entry)? {
            Some(outcome) => Ok(outcome),
            None => {
                self.cursor.cur_script = script_id;
                self.cursor.cur_pc = pc;
                #[cfg(yu_aot)]
                if let Some(run) = self.bound_runtime(script_id, entry.opcode) {
                    let cmd = self.command(script_id, pc)?;
                    let result = run(self, st, task, &cmd);
                    self.restore_cmd(script_id, pc, cmd);
                    return result;
                }
                self.step_generic(st, task, (script_id, pc))
            }
        }
    }

    pub(super) fn step_generic(
        &mut self,
        st: &mut ExecState,
        task: &mut TaskNode,
        site: (u32, u32),
    ) -> Result<StepOutcome, VmError> {
        let owned = self.command(site.0, site.1)?;
        let out = self.dispatch(st, task, &owned);
        self.restore_cmd(site.0, site.1, owned);
        out
    }

    #[inline]
    pub(super) fn op_at_fast(&self, script_id: u32, pc: u32) -> Option<Op> {
        let table = self.plans.compiled.get(script_id as usize)?.as_ref()?;
        table.ops.get(pc as usize).copied()
    }

    pub(super) fn op_at(&mut self, script_id: u32, pc: u32) -> Result<Op, Diag> {
        let index = script_id as usize;
        if self.plans.compiled.get(index).is_none_or(Option::is_none) {
            self.ensure_script(script_id)?;
        }
        let table = self.plans.compiled[index].as_ref().expect("script compiled above");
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
        if self.plans.compiled.get(index).is_none_or(Option::is_none) {
            self.ensure_script(script_id)?;
        }
        let table = self.plans.compiled[index].as_mut().expect("script compiled above");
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
                if let Some(table) = self.plans.compiled.get_mut(index).and_then(Option::as_mut) {
                    table.failed.insert(pc, diag.clone());
                }
                Err(diag)
            }
        }
    }

    pub(super) fn restore_cmd(&mut self, script_id: u32, pc: u32, cmd: Box<Cmd>) {
        if let Some(Some(table)) = self.plans.compiled.get_mut(script_id as usize)
            && let Some(slot) = table.cmds.get_mut(pc as usize)
            && slot.is_none()
        {
            *slot = Some(cmd);
        }
    }
}
