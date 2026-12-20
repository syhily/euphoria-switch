#[cfg(yu_aot)]
use yu_model::value::Value;
#[cfg(yu_aot)]
use yu_model::value::VarRef;
#[cfg(yu_aot)]
use yu_model::value::VarSpace;

#[cfg(yu_aot)]
use crate::vm::ExecState;
#[cfg(yu_aot)]
use crate::vm::IfFrame;
#[cfg(yu_aot)]
use crate::vm::Vm;
#[cfg(yu_aot)]
use crate::vm::handlers::GOSUB_MAX_CALLS;
#[cfg(yu_aot)]
use crate::vm::handlers::NEST_LIMIT;
#[cfg(yu_aot)]
use crate::vm::plan::apply::CompiledCgSpans;
#[cfg(yu_aot)]
use crate::vm::plan::enter_loop;
#[cfg(yu_aot)]
use crate::vm::plan::int_binary;

#[cfg(yu_aot)]
#[inline]
pub(super) fn at(id: u16) -> VarRef {
    VarRef::new(VarSpace::At, id)
}

#[cfg(yu_aot)]
#[inline]
pub(super) fn str_parts(
    vm: &mut Vm,
    st: &ExecState,
    id: u32,
    var: u16,
    start: u32,
    len: u8,
    declare: bool,
) -> Option<()> {
    let mut scratch = std::mem::take(&mut vm.str_scratch);
    let mut ok = vm.eval_str_parts_into(st, id, start, len, &mut scratch);
    if ok {
        let var = VarRef::new(VarSpace::Dollar, var);
        if declare {
            vm.store.reset_scalar_str(var, &scratch);
        } else {
            ok = vm.store.write_scalar_str(var, &scratch);
        }
    }
    vm.str_scratch = scratch;
    ok.then_some(())
}

#[cfg(yu_aot)]
pub(super) fn str_array(
    vm: &mut Vm,
    st: &ExecState,
    id: u32,
    var: u16,
    indices: &[i64],
    parts_start: u32,
    parts_len: u8,
) -> Option<()> {
    let mut scratch = std::mem::take(&mut vm.str_scratch);
    let built = vm.eval_str_parts_into(st, id, parts_start, parts_len, &mut scratch);
    let ok = built
        && vm
            .store
            .write_array_str(VarRef::new(VarSpace::Dollar, var), indices, &scratch)
            .is_ok();
    vm.str_scratch = scratch;
    ok.then_some(())
}

#[cfg(yu_aot)]
#[inline]
pub(super) fn cg(vm: &mut Vm, st: &ExecState, id: u32, pc: u32, spans: CompiledCgSpans) -> Option<()> {
    vm.apply_compiled_cg(st, id, pc, spans).then_some(())
}

#[cfg(yu_aot)]
#[inline]
pub(super) fn cgact(vm: &mut Vm, st: &ExecState, id: u32, pc: u32, index: u32) -> Option<()> {
    vm.apply_compiled_cgact(st, id, pc, index).then_some(())
}

#[cfg(yu_aot)]
#[inline]
pub(super) fn varinfo(vm: &mut Vm, st: &ExecState, id: u32, _pc: u32, index: u32) -> Option<()> {
    vm.apply_compiled_varinfo(st, id, index).then_some(())
}

#[cfg(yu_aot)]
#[inline(always)]
pub(super) fn hit(vm: &mut Vm, opcode: u8) {
    vm.command_hits.add(opcode, 1);
    *vm.fused_commands.as_mut().expect("uncapped execution") += 1;
}

#[cfg(yu_aot)]
#[inline(always)]
pub(super) fn branch(
    vm: &mut Vm,
    st: &mut ExecState,
    pc: u32,
    alt: u32,
    end: u32,
    opcode: u8,
    cond: i64,
) -> Option<()> {
    if st.if_stack.len() >= NEST_LIMIT {
        return None;
    }
    if cond == 0 && opcode != 0 && alt == 0 {
        st.pc = end + 1;
        if end == pc + 1 {
            vm.command_hits.add(opcode, 1);
            return Some(());
        }
        hit(vm, opcode);
    } else {
        st.if_stack.push(IfFrame {
            entry_pc: pc,
            end_pc: end,
            base_a: st.base_a,
            loop_depth: st.loops.len(),
        });
        st.pc = if cond != 0 {
            pc + 1
        } else if alt != 0 {
            alt
        } else {
            end
        };
    }
    st.base_a = st.if_stack.len() as u8;
    Some(())
}

#[cfg(yu_aot)]
#[inline]
pub fn start_loop(st: &mut ExecState, pc: u32, end: u32, limit: i64) -> Option<()> {
    if st.loops.len() >= NEST_LIMIT {
        return None;
    }
    st.pc = pc + 1;
    if enter_loop(st, pc, end, limit).is_err() {
        st.pc = pc;
        return None;
    }
    Some(())
}

#[cfg(yu_aot)]
pub(super) fn call(vm: &mut Vm, st: &mut ExecState, id: usize, pc: u32, index: usize) -> Option<()> {
    if st.frames.len() > GOSUB_MAX_CALLS {
        return None;
    }
    let table = vm.compiled[id].as_ref()?;
    let plan = table.calls[index];
    let target = plan.target;
    vm.compiled
        .get(target.script_id as usize)?
        .as_ref()?
        .ops
        .get(target.pc as usize)?;
    let mut frame = st.alloc_frame(st.script_id, pc + 1, st.base_a);
    let start = plan.args_start as usize;
    for &arg in &table.call_args[start..start + usize::from(plan.args_len)] {
        let Some(v) = vm.eval_call_arg_value(st, id as u32, arg) else {
            st.recycle_frame(frame);
            return None;
        };
        frame.set_arg(arg.idx as usize, v);
    }
    frame.if_depth = st.if_stack.len();
    frame.loop_depth = st.loops.len();
    st.frames.push(frame);
    st.script_id = target.script_id;
    st.pc = target.pc;
    Some(())
}

#[cfg(yu_aot)]
pub(super) fn ret(vm: &mut Vm, st: &mut ExecState, id: usize, start: usize, len: u8) -> Option<()> {
    if st.frames.len() <= 1 {
        return None;
    }
    let frame = st.frames.last()?;
    vm.compiled
        .get(frame.return_script as usize)?
        .as_ref()?
        .ops
        .get(frame.return_pc as usize)?;
    if len == 0 {
        let frame = st.frames.pop()?;
        st.script_id = frame.return_script;
        st.pc = frame.return_pc;
        st.base_a = frame.base_a;
        st.if_stack.truncate(frame.if_depth);
        st.loops.truncate(frame.loop_depth);
        st.clear_caller_ret();
        st.recycle_frame(frame);
        return Some(());
    }
    let mut values = std::mem::take(&mut vm.call_ret_scratch);
    values.clear();
    let mut ok = true;
    for &arg in &vm.compiled[id].as_ref()?.call_args[start..start + usize::from(len)] {
        if let Some(value) = vm.eval_call_arg_value(st, id as u32, arg) {
            values.push((arg.idx, value));
        } else {
            ok = false;
            break;
        }
    }
    if !ok {
        for (_, value) in values.drain(..) {
            if let Value::Str(buf) = value {
                st.recycle_str_buf(buf);
            }
        }
        vm.call_ret_scratch = values;
        return None;
    }
    let frame = st.frames.pop()?;
    st.script_id = frame.return_script;
    st.pc = frame.return_pc;
    st.base_a = frame.base_a;
    st.if_stack.truncate(frame.if_depth);
    st.loops.truncate(frame.loop_depth);
    st.clear_caller_ret();
    if let Some(caller) = st.frames.last_mut() {
        for (idx, val) in values.drain(..) {
            caller.set_ret(usize::from(idx), val);
        }
    } else {
        values.clear();
    }
    vm.call_ret_scratch = values;
    st.recycle_frame(frame);
    Some(())
}

#[cfg(yu_aot)]
#[inline(always)]
pub fn scan_false_iterations(st: &mut ExecState, values: &[i64], op: u8, constant: Option<i64>) -> usize {
    let Some(top) = st.loops.last_mut() else {
        return 0;
    };
    let Ok(limit) = usize::try_from(top.limit) else {
        return 0;
    };
    if limit == 0 || limit >= values.len() || st.if_stack.len() >= NEST_LIMIT || top.counter != 1 {
        return 0;
    }
    let skipped = values[1..=limit]
        .iter()
        .position(|&value| {
            let (a, b) = match constant {
                Some(n) => (value, n),
                None => (values[0], value),
            };
            int_binary(op, a, b) != 0
        })
        .unwrap_or(limit);
    if skipped == limit {
        st.pc = top.end_pc + 1;
        st.base_a = st.if_stack.len() as u8;
        st.loops.pop();
    } else {
        top.counter += skipped as i64;
    }
    skipped
}

#[cfg(yu_aot)]
#[inline]
pub fn next_loop(st: &mut ExecState, next: u32) -> Option<()> {
    let top = st.loops.last_mut()?;
    let counter = top.counter.checked_add(1)?;
    if top.limit < 0 || counter <= top.limit {
        top.counter = counter;
        st.base_a = top.base_a;
        st.pc = top.body_pc;
    } else {
        st.loops.pop();
        st.pc = next;
    }
    Some(())
}
