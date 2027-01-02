use yu_model::value::Value;

use crate::Vm;
use crate::VmError;
use crate::task::StepOutcome;
use crate::vm::ExecState;
use crate::vm::handlers::GOSUB_MAX_CALLS;
use crate::vm::handlers::NEST_LIMIT;
use crate::vm::plan::Plan;
use crate::vm::plan::apply::CompiledCgSpans;

impl Vm {
    pub(super) fn run_flow_call_plan(
        &mut self,
        st: &mut ExecState,
        script_id: u32,
        pc: u32,
        plan: Plan,
    ) -> Result<Option<StepOutcome>, VmError> {
        match plan {
            Plan::Cg {
                id_start,
                id_len,
                idno_start,
                idno_len,
                args_start,
                args_len,
                file_slot,
            } => {
                if self.apply_compiled_cg(
                    st,
                    script_id,
                    pc,
                    CompiledCgSpans {
                        id_start,
                        id_len,
                        idno_start,
                        idno_len,
                        args_start,
                        args_len,
                        file_slot,
                    },
                ) {
                    Ok(Some(StepOutcome::Continue))
                } else {
                    Ok(None)
                }
            }
            Plan::CgAct(index) => {
                if self.apply_compiled_cgact(st, script_id, pc, index) {
                    Ok(Some(StepOutcome::Continue))
                } else {
                    Ok(None)
                }
            }
            Plan::Go(label) => {
                let (frame_if_depth, frame_loop_depth) =
                    st.frames.last().map_or((0, 0), |f| (f.if_depth, f.loop_depth));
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
                self.fast_jump(st, label.script_id, label.pc, if_depth as u8)?;
                Ok(Some(StepOutcome::Continue))
            }
            Plan::Gosub(call_idx) => {
                let plan = self.plans.compiled[script_id as usize]
                    .as_ref()
                    .expect("script compiled")
                    .calls[call_idx as usize];
                if self.skip_charname_split_gosub(plan.target.script_id, plan.target.pc) {
                    return Ok(Some(StepOutcome::Continue));
                }
                let mut frame = st.alloc_frame(st.script_id, st.pc, st.base_a);
                if plan.args_len > 0 {
                    let start = plan.args_start as usize;
                    let end = start + usize::from(plan.args_len);
                    for i in start..end {
                        let arg = self.plans.compiled[script_id as usize]
                            .as_ref()
                            .expect("script compiled")
                            .call_args[i];
                        let Some(value) = self.eval_call_arg_value(st, script_id, arg) else {
                            st.recycle_frame(frame);
                            return Ok(None);
                        };
                        frame.set_arg(usize::from(arg.idx), value);
                    }
                }
                if st.frames.len() > GOSUB_MAX_CALLS {
                    st.recycle_frame(frame);
                    return Err(crate::task::nesting_error("GOSUB", st.frames.len() - 1, GOSUB_MAX_CALLS).into());
                }
                frame.if_depth = st.if_stack.len();
                frame.loop_depth = st.loops.len();
                frame.vertical_text = self
                    .script_text
                    .enters_vertical_output(plan.target.script_id, plan.target.pc);
                st.frames.push(frame);
                let base_a = st.base_a;
                self.fast_jump(st, plan.target.script_id, plan.target.pc, base_a)?;
                Ok(Some(StepOutcome::Continue))
            }
            Plan::Return { rets_start, rets_len } => {
                if st.frames.len() <= 1 {
                    return Ok(Some(StepOutcome::Finish));
                }
                if rets_len == 0 {
                    let frame = st.frames.pop().expect("frame count > 1");
                    let return_script = frame.return_script;
                    let return_pc = frame.return_pc;
                    let base_a = frame.base_a;
                    st.if_stack.truncate(frame.if_depth);
                    st.loops.truncate(frame.loop_depth);
                    st.clear_caller_ret();
                    st.recycle_frame(frame);
                    self.fast_jump(st, return_script, return_pc, base_a)?;
                    return Ok(Some(StepOutcome::Continue));
                }
                let mut rets = std::mem::take(&mut self.scratch.call_ret_scratch);
                rets.clear();
                let start = rets_start as usize;
                let end = start + usize::from(rets_len);
                let mut ok = true;
                for i in start..end {
                    let arg = self.plans.compiled[script_id as usize]
                        .as_ref()
                        .expect("script compiled")
                        .call_args[i];
                    let Some(value) = self.eval_call_arg_value(st, script_id, arg) else {
                        ok = false;
                        break;
                    };
                    rets.push((arg.idx, value));
                }
                if !ok {
                    for (_, value) in rets.drain(..) {
                        if let Value::Str(buf) = value {
                            st.recycle_str_buf(buf);
                        }
                    }
                    self.scratch.call_ret_scratch = rets;
                    return Ok(None);
                }
                let frame = st.frames.pop().expect("frame count > 1");
                let return_script = frame.return_script;
                let return_pc = frame.return_pc;
                let base_a = frame.base_a;
                st.if_stack.truncate(frame.if_depth);
                st.loops.truncate(frame.loop_depth);
                st.clear_caller_ret();
                if let Some(caller) = st.frames.last_mut() {
                    for (idx, value) in rets.drain(..) {
                        caller.set_ret(usize::from(idx), value);
                    }
                } else {
                    rets.clear();
                }
                self.scratch.call_ret_scratch = rets;
                st.recycle_frame(frame);
                self.fast_jump(st, return_script, return_pc, base_a)?;
                Ok(Some(StepOutcome::Continue))
            }
            _ => Ok(None),
        }
    }
}
