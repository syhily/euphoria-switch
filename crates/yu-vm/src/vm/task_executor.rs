use yu_model::event::VmEvent;

use crate::VmError;
use crate::task::Effect;
use crate::task::StepOutcome;
use crate::task::TaskExecutor;
use crate::task::TaskNode;
use crate::task::TaskView;
use crate::vm::Vm;

impl TaskExecutor for Vm {
    fn text_auto_mode(&self) -> bool {
        self.script_text.text.output_mode == 1
    }

    fn consume_text_clear_request(&mut self) {
        self.script_text.text.consume_clear_request();
    }

    fn text_reveal_complete(&self) -> bool {
        self.script_text.text.line_complete()
    }

    fn drain_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.outbox.pending_effects)
    }

    fn task_removed(&mut self, id: &str) {
        let cached_hit = matches!(&self.exec_frames.exec_slot, Some((slot_id, _)) if slot_id == id);
        if cached_hit {
            self.exec_frames.exec_slot = None;
            self.exec_frames.exec_slot_seq = u64::MAX;
        }
        if !cached_hit {
            self.exec_frames.exec.remove(id);
        }
    }

    fn dialog_pending(&self, task: &str) -> bool {
        self.dialogs.dialog_pending(task)
    }

    fn sync_task_view(&mut self, view: Vec<TaskView>) {
        self.cursor.task_view = view;
    }

    fn begin_logical_frame(&mut self, frame: u64) {
        self.clock.frame = frame;
        self.note_screen_frame(frame);
        let (x, y) = self.inputs.input.cursor();
        if let Some(host) = self.hosts.graphics_host.as_mut() {
            host.set_pointer(x, y);
        }
        self.hosts.emit(VmEvent::FrameStart { frame });
    }

    fn end_logical_frame(&mut self, frame: u64) {
        self.hosts.emit(VmEvent::FrameEnd { frame });
    }

    fn step_command(&mut self, task: &mut TaskNode) -> Result<StepOutcome, String> {
        self.step_burst(task, 1).1
    }

    fn step_burst(&mut self, task: &mut TaskNode, limit: usize) -> (usize, Result<StepOutcome, String>) {
        let cached = self.exec_frames.exec_slot.is_some() && self.exec_frames.exec_slot_seq == task.seq;
        if !cached {
            self.exec_frames.flush_exec_slot();
            let Some((id, st)) = self.exec_frames.exec.remove_entry(&task.id) else {
                return (1, Ok(StepOutcome::Finish));
            };
            self.exec_frames.exec_slot = Some((id, st));
            self.exec_frames.exec_slot_seq = task.seq;
        }

        if self.cursor.cur_task_seq != task.seq {
            self.cursor.cur_task_seq = task.seq;
            self.cursor.cur_task.clear();
            self.cursor.cur_task.push_str(&task.id);
        }

        let (id, mut st) = self.exec_frames.exec_slot.take().expect("just filled");
        self.plans.fused_commands = (limit == usize::MAX).then_some(0);
        let mut ran = 0usize;
        let mut last_site;

        let res = loop {
            #[cfg(yu_aot)]
            if self.plans.fused_commands.is_some()
                && self.op_at_fast(st.script_id, st.pc).is_some_and(|op| {
                    matches!(
                        op.plan,
                        crate::vm::plan::Plan::Native(_) | crate::vm::plan::Plan::Generic
                    )
                })
            {
                let run = self.run_native_chain(&mut st, task);
                ran += run.blocks + run.inline_commands;
                if let Some(outcome) = run.early {
                    last_site = (self.cursor.cur_script, self.cursor.cur_pc);
                    break outcome;
                }
                if (run.blocks != 0 || run.inline_commands != 0) && !self.outbox.pending_effects.is_empty() {
                    last_site = (self.cursor.cur_script, self.cursor.cur_pc);
                    break Ok(StepOutcome::Continue);
                }
            }
            last_site = (st.script_id, st.pc);
            let step_res = self.step_one_fast(&mut st, task);
            match step_res {
                Ok(StepOutcome::Continue) => {
                    ran += 1;
                    if ran >= limit || !self.outbox.pending_effects.is_empty() {
                        break Ok(StepOutcome::Continue);
                    }
                }
                Ok(other) => {
                    ran += 1;
                    break Ok(other);
                }
                Err(e) => {
                    let (done, out) = self.handle_burst_error(last_site, e, ran, limit);
                    ran += 1;
                    if done {
                        break out;
                    }
                }
            }
        };

        ran += self.plans.fused_commands.take().unwrap_or(0);
        self.cursor.cur_script = last_site.0;
        self.cursor.cur_pc = last_site.1;
        task.pc = st.pc;
        task.script_id = st.script_id;

        match res {
            Ok(out) => {
                let finishing = matches!(out, StepOutcome::Finish | StepOutcome::ExitProgram { .. });
                if !finishing {
                    self.exec_frames.exec_slot = Some((id, st));
                }
                (ran, Ok(out))
            }
            Err(msg) => (ran, Err(msg)),
        }
    }

    fn text_advance_requested(&self) -> bool {
        self.inputs.input.text_advance_requested(
            &self.script_text.text.click_buttons,
            &self.script_text.text.skip_buttons,
        )
    }
}

impl Vm {
    pub(super) fn handle_burst_error(
        &mut self,
        last_site: (u32, u32),
        e: VmError,
        ran: usize,
        limit: usize,
    ) -> (bool, Result<StepOutcome, String>) {
        self.cursor.cur_script = last_site.0;
        self.cursor.cur_pc = last_site.1;
        let (crate::vm::VmError::Fatal(d) | crate::vm::VmError::Diag(d)) = &e;
        let recoverable = matches!(
            d.severity,
            yu_diag::Severity::Unimplemented | yu_diag::Severity::Recoverable
        );
        let positioned = self.locate(d.clone());
        self.outbox.emit_diag(positioned);
        if recoverable {
            if ran + 1 >= limit || !self.outbox.pending_effects.is_empty() {
                return (true, Ok(StepOutcome::Continue));
            }
            (false, Ok(StepOutcome::Continue))
        } else {
            (true, Err(e.to_string()))
        }
    }
}
