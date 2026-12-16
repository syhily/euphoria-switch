use crate::event::JumpKind;
use crate::expr::ParamTy;
use crate::semantics::RefIntParamMode;
use crate::task::StepOutcome;
use crate::value::{ElemType, Value};
use crate::vm::handlers::helpers::{checked_param_index, sp_trace, windows_error};
use crate::vm::handlers::GOSUB_MAX_CALLS;
use crate::vm::{Cmd, ExecState, Vm, VmError};

#[derive(Clone, Debug, Default)]
pub(crate) struct GosubFrame {
    pub(crate) args_int: [Option<Value>; 16],
    pub(crate) args_flt: [Option<Value>; 16],
    pub(crate) args_str: [Option<Value>; 16],
    pub(crate) arg_flags: [bool; 16],
    pub(crate) ret_int: [Option<Value>; 16],
    pub(crate) ret_flt: [Option<Value>; 16],
    pub(crate) ret_str: [Option<Value>; 16],
    pub(crate) ret_flags: [bool; 16],
}

impl Vm {
    pub(crate) fn other_op_gosub(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        if cmd.windows.is_empty() {
            return Err(windows_error(cmd, "at least one # label window is required").into());
        }
        let label = self.label_from_window(st, cmd, 0)?;
        let mut frame = GosubFrame::default();
        let mut arg_ord = 0u32;
        for w in cmd.windows.iter().skip(1) {
            if w.rec.length == 0 {
                continue;
            }
            let (n, ty) = self.param_plan(cmd.opcode, w.rec.kind);
            let idx = checked_param_index(n, cmd.opcode, w.rec.kind, self, "GOSUB")?;

            let ref_slot = matches!(ty, ParamTy::Int | ParamTy::Raw)
                && self.semantics().ref_int_param == RefIntParamMode::SlotId
                && w.lvalue_plan.is_some();
            let value = if ref_slot {
                let lv = self.eval_lvalue_window(st, w)?;
                let is_str_array = self
                    .store()
                    .slot(lv.var)
                    .is_some_and(|s| matches!(s.ty, ElemType::Str));

                if !lv.indices.is_empty() && (is_str_array || lv.var.space.is_legacy()) {
                    Value::Int(i64::from(lv.var.id))
                } else {
                    ty.coerce(self.eval_window(st, w)?)
                }
            } else {
                ty.coerce(self.eval_window(st, w)?)
            };

            let value = if cmd.call_translated {
                match self.translation.as_mut() {
                    Some(table) => table.translate_call_arg(st.script_id, cmd.pc, arg_ord, value),
                    None => value,
                }
            } else {
                value
            };
            arg_ord += 1;
            match ty {
                ParamTy::Float => frame.args_flt[idx] = Some(value),
                ParamTy::Str => frame.args_str[idx] = Some(value),
                ParamTy::Int | ParamTy::Raw => frame.args_int[idx] = Some(value),
            }
            frame.arg_flags[idx] = true;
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
                .unwrap_or_else(|| "<dynamic>".to_string());
            static SP_TRACE_N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = SP_TRACE_N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if n < 30 {
                eprintln!(
                    "[sp] s{} pc{} -> {} int={:?} flt={:?} str={:?}",
                    st.script_id,
                    cmd.pc,
                    name,
                    frame
                        .args_int
                        .iter()
                        .filter(|v| v.is_some())
                        .collect::<Vec<_>>(),
                    frame
                        .args_flt
                        .iter()
                        .filter(|v| v.is_some())
                        .collect::<Vec<_>>(),
                    frame
                        .args_str
                        .iter()
                        .filter(|v| v.is_some())
                        .collect::<Vec<_>>()
                );
            }
        }
        if st.frames.len() > GOSUB_MAX_CALLS {
            return Err(
                crate::task::nesting_error("GOSUB", st.frames.len() - 1, GOSUB_MAX_CALLS).into(),
            );
        }
        let mut shared = st.alloc_frame(st.script_id, st.pc, st.base_a);
        shared.if_depth = st.if_stack.len();
        shared.loop_depth = st.loops.len();
        st.frames.push(shared);

        let task = &self.cur_task;
        if let Some(state) = self.other.as_mut() {
            let frames = match state.gosub_frames.get_mut(task.as_str()) {
                Some(frames) => frames,
                None => state.gosub_frames.entry(task.clone()).or_default(),
            };

            if st.frames.len() == 2 {
                frames.clear();
                frames.push(GosubFrame::default());
            }
            frames.push(frame);
        }

        let base_a = st.base_a;
        self.jump_to(
            st,
            label.script_id as u32,
            label.pc,
            base_a,
            JumpKind::Gosub,
            cmd.pc,
        )?;
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn other_op_return(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        if st.frames.len() <= 1 {
            return Ok(StepOutcome::Finish);
        }

        let mut ret_int: [Option<Value>; 16] = Default::default();
        let mut ret_flt: [Option<Value>; 16] = Default::default();
        let mut ret_str: [Option<Value>; 16] = Default::default();
        let mut flags = [false; 16];
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let (n, ty) = self.param_plan(cmd.opcode, w.rec.kind);
            let idx = checked_param_index(n, cmd.opcode, w.rec.kind, self, "RETURN")?;
            let value = ty.coerce(self.eval_window(st, w)?);
            match ty {
                ParamTy::Float => ret_flt[idx] = Some(value),
                ParamTy::Str => ret_str[idx] = Some(value),
                ParamTy::Int | ParamTy::Raw => ret_int[idx] = Some(value),
            }
            flags[idx] = true;
        }
        let shared = st.frames.pop().expect("frame count > 1");
        let return_script = shared.return_script;
        let return_pc = shared.return_pc;
        let base_a = shared.base_a;
        st.if_stack.truncate(shared.if_depth);
        st.loops.truncate(shared.loop_depth);
        st.recycle_frame(shared);
        let task = &self.cur_task;
        if let Some(state) = self.other.as_mut() {
            if let Some(frames) = state.gosub_frames.get_mut(task.as_str()) {
                frames.pop();
                if let Some(caller) = frames.last_mut() {
                    caller.ret_int = ret_int;
                    caller.ret_flt = ret_flt;
                    caller.ret_str = ret_str;
                    caller.ret_flags = flags;
                }
            }
        }
        self.jump_to(
            st,
            return_script,
            return_pc,
            base_a,
            JumpKind::Return,
            cmd.pc,
        )?;
        Ok(StepOutcome::Continue)
    }
}
