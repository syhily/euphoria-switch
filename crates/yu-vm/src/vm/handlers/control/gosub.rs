use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::value::Value;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;
use crate::vm::handlers::GOSUB_MAX_CALLS;
use crate::vm::handlers::cp932_lossy;
use crate::vm::handlers::windows::checked_param_index;
use crate::vm::handlers::windows::windows_error;

impl Vm {
    pub(crate) fn op_return(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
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
        self.jump_to(st, return_script, return_pc, base_a)?;
        Ok(StepOutcome::Continue)
    }

    pub fn call_task_at_label(&mut self, task_id: &str, name: &[u8]) -> Result<bool, VmError> {
        self.exec_frames.flush_exec_slot();
        let Some(target) = self.find_label_target(name) else {
            return Err(diag::fatal(
                code::rt::LABEL,
                Boundary::Script,
                format!("the host-called label does not exist: {}", cp932_lossy(name)),
            )
            .into());
        };
        let Some(mut st) = self.exec_frames.exec.remove(task_id) else {
            return Ok(false);
        };
        if st.frames.len() >= GOSUB_MAX_CALLS.saturating_sub(4) {
            self.exec_frames.exec.insert(task_id.to_string(), st);
            return Ok(false);
        }
        let base_a = st.base_a;
        let mut frame = st.alloc_frame(st.script_id, st.pc, st.base_a);
        frame.if_depth = st.if_stack.len();
        frame.loop_depth = st.loops.len();
        frame.vertical_text = self.script_text.enters_vertical_output(target.script_id, target.pc);
        st.frames.push(frame);
        let result = self.jump_to(&mut st, target.script_id, target.pc, base_a);
        self.note_screen_site(st.script_id, st.pc);
        self.exec_frames.exec.insert(task_id.to_string(), st);
        result?;
        Ok(true)
    }

    pub(crate) fn skip_charname_split_gosub(&self, script_id: u32, pc: u32) -> bool {
        let Some(table) = self.script_text.translation.as_ref() else {
            return false;
        };
        if table.word_count() == 0 && table.scenario_count() == 0 && table.speaker_name_prefixes().is_empty() {
            return false;
        }
        self.find_label_target(b"es.TX.CHARNAME.CHK")
            .is_some_and(|target| target.script_id == script_id && target.pc == pc)
    }

    pub(crate) fn op_gosub(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        if cmd.windows.is_empty() {
            return Err(windows_error(cmd, "at least one # label window is required").into());
        }
        let label = self.label_from_window(st, cmd, 0)?;
        if self.skip_charname_split_gosub(label.script_id, label.pc) {
            return Ok(StepOutcome::Continue);
        }

        if st.frames.len() > GOSUB_MAX_CALLS {
            return Err(crate::task::nesting_error("GOSUB", st.frames.len() - 1, GOSUB_MAX_CALLS).into());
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
                match self.script_text.translation.as_ref() {
                    Some(table) => match (table.lookup_call_arg(st.script_id, cmd.pc, arg_ord), &value) {
                        (Some(bytes), Value::Str(_)) => Value::Str(bytes.to_vec()),
                        _ => value,
                    },
                    None => value,
                }
            } else {
                value
            };
            arg_ord += 1;
            frame.set_arg(idx, ty.coerce(value));
        }

        frame.if_depth = st.if_stack.len();
        frame.loop_depth = st.loops.len();
        frame.vertical_text = self.script_text.enters_vertical_output(label.script_id, label.pc);
        st.frames.push(frame);

        let base_a = st.base_a;
        self.jump_to(st, label.script_id, label.pc, base_a)?;
        Ok(StepOutcome::Continue)
    }
}
