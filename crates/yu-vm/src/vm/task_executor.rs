use yu_model::event::VmEvent;

use crate::VmError;
use crate::task::Effect;
use crate::task::StepOutcome;
use crate::task::TaskExecutor;
use crate::task::TaskNode;
use crate::task::TaskView;
use crate::vm::Vm;

impl TaskExecutor for Vm {
    fn begin_logical_frame(&mut self, frame: u64) {
        self.frame = frame;
        let (x, y) = self.input.cursor();
        if let Some(host) = self.graphics_host.as_mut() {
            host.set_pointer(x, y);
        }
        self.emit(VmEvent::FrameStart { frame });
    }

    fn end_logical_frame(&mut self, frame: u64) {
        self.emit(VmEvent::FrameEnd { frame });
    }

    fn step_command(&mut self, task: &mut TaskNode) -> Result<StepOutcome, String> {
        self.step_burst(task, 1).1
    }

    fn step_burst(&mut self, task: &mut TaskNode, limit: usize) -> (usize, Result<StepOutcome, String>) {
        let cached = self.exec_slot.is_some() && self.exec_slot_seq == task.seq;
        if !cached {
            self.flush_exec_slot();
            let Some((id, st)) = self.exec.remove_entry(&task.id) else {
                return (1, Ok(StepOutcome::Finish));
            };
            self.exec_slot = Some((id, st));
            self.exec_slot_seq = task.seq;
        }

        if self.cur_task_seq != task.seq {
            self.cur_task_seq = task.seq;
            self.cur_task.clear();
            self.cur_task.push_str(&task.id);
        }

        let (id, mut st) = self.exec_slot.take().expect("just filled");
        let fast_mode = !self.unfused && !self.record_events && !self.record_command_state && !self.prof.commands;
        self.fused_commands = (fast_mode && limit == usize::MAX).then_some(0);
        if let Some(profile) = self.native_profile.as_deref_mut() {
            profile.capped_bursts += u64::from(limit != usize::MAX);
            profile.slow_bursts += u64::from(!fast_mode);
        }
        let mut ran = 0usize;
        let mut last_site;

        let res = loop {
            #[cfg(yu_aot)]
            if self.fused_commands.is_some()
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
                    last_site = (self.cur_script, self.cur_pc);
                    break outcome;
                }
                if (run.blocks != 0 || run.inline_commands != 0) && !self.pending_effects.is_empty() {
                    last_site = (self.cur_script, self.cur_pc);
                    break Ok(StepOutcome::Continue);
                }
            }
            last_site = (st.script_id, st.pc);
            let step_res = if fast_mode {
                self.step_one_fast(&mut st, task)
            } else {
                self.step_one(&mut st, task)
            };
            match step_res {
                Ok(StepOutcome::Continue) => {
                    ran += 1;
                    if ran >= limit || !self.pending_effects.is_empty() {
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
                    let _ = out;
                }
            }
        };

        ran += self.fused_commands.take().unwrap_or(0);
        self.cur_script = last_site.0;
        self.cur_pc = last_site.1;
        task.pc = st.pc;
        task.script_id = st.script_id;

        match res {
            Ok(out) => {
                let finishing = matches!(out, StepOutcome::Finish | StepOutcome::ExitProgram { .. });
                if !finishing {
                    self.exec_slot = Some((id, st));
                } else {
                    self.emit(VmEvent::TaskFinish { frame: self.frame, id });
                }
                (ran, Ok(out))
            }
            Err(msg) => {
                self.events.push(VmEvent::TaskFinish { frame: self.frame, id });
                (ran, Err(msg))
            }
        }
    }

    fn drain_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.pending_effects)
    }

    fn task_removed(&mut self, id: &str) {
        let cached_hit = matches!(&self.exec_slot, Some((slot_id, _)) if slot_id == id);
        if cached_hit {
            self.exec_slot = None;
            self.exec_slot_seq = u64::MAX;
        }
        if cached_hit || self.exec.remove(id).is_some() {
            self.emit(VmEvent::TaskFinish {
                frame: self.frame,
                id: id.to_string(),
            });
        }
    }

    fn text_advance_requested(&self) -> bool {
        self.input
            .text_advance_requested(&self.text.click_buttons, &self.text.skip_buttons)
    }

    fn text_auto_mode(&self) -> bool {
        self.text.output_mode == 1
    }

    fn consume_text_clear_request(&mut self) {
        self.text.consume_clear_request();
    }

    fn text_reveal_complete(&self) -> bool {
        self.text.line_complete()
    }

    fn dialog_pending(&self, task: &str) -> bool {
        self.dialogs.iter().any(|d| d.task == task)
    }

    fn sync_task_view(&mut self, view: Vec<TaskView>) {
        self.task_view = view;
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
        self.cur_script = last_site.0;
        self.cur_pc = last_site.1;
        let (crate::vm::VmError::Fatal(d) | crate::vm::VmError::Diag(d)) = &e;
        let code = d.code.to_string();
        let detail = d.detail.clone();
        let recoverable = matches!(
            d.severity,
            yu_diag::Severity::Unimplemented | yu_diag::Severity::Recoverable
        );
        if matches!(d.severity, yu_diag::Severity::Unimplemented) {
            let name = self.current_cmd().map_or_default(|cmd| cmd.name.clone());
            self.note_unimplemented(&name);
        }
        let positioned = self.locate(d.clone());
        self.events.push(VmEvent::Diag {
            frame: self.frame,
            code,
            detail,
        });
        self.emit_diag(positioned);
        if recoverable {
            if ran + 1 >= limit || !self.pending_effects.is_empty() {
                return (true, Ok(StepOutcome::Continue));
            }
            (false, Ok(StepOutcome::Continue))
        } else {
            (true, Err(e.to_string()))
        }
    }
}
