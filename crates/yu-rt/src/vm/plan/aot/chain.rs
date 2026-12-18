#[cfg(yu_aot)]
use super::*;

#[cfg(yu_aot)]
impl Chain<'_> {
    #[inline(always)]
    pub(super) fn step(
        &mut self,
        vm: &mut Vm,
        st: &mut ExecState,
        script: u32,
        pc: u32,
        opcode: u8,
        run: Native,
    ) -> Flow {
        let finished = run(vm, st).is_some();
        if !finished && (st.script_id, st.pc) == (script, pc) {
            if let Some(p) = self.profile.as_deref_mut() {
                *p.guards.entry((script, pc)).or_default() += 1;
            }
            return Flow::Guard;
        }
        if self.profile.is_some() {
            self.record((script, pc), (!finished).then_some((st.script_id, st.pc)));
        }
        vm.command_hits.add(opcode, 1);
        self.blocks += 1;
        if !vm.pending_effects.is_empty() {
            vm.cur_script = script;
            vm.cur_pc = pc;
            Flow::Effect
        } else if finished {
            Flow::Next
        } else {
            Flow::Resume
        }
    }

    #[inline(never)]
    pub(super) fn record(
        &mut self,
        site: crate::vm::NativeSite,
        partial: Option<crate::vm::NativeSite>,
    ) {
        let p = self.profile.as_deref_mut().unwrap();
        *p.blocks.entry(site).or_default() += 1;
        if let Some(from) = self.previous.replace(site) {
            *p.edges.entry((from, site)).or_default() += 1;
        }
        if let Some(to) = partial {
            *p.partial.entry((site, to)).or_default() += 1;
        }
    }
}

#[cfg(yu_aot)]
#[derive(Clone, Copy)]
pub enum Dispatch {
    Single(Native),
    Linked(Link),
}

#[cfg(yu_aot)]
pub enum Flow {
    Next,
    Resume,
    Guard,
    Effect,
}

#[cfg(yu_aot)]
#[derive(Default)]
pub struct Chain<'a> {
    pub(super) profile: Option<&'a mut crate::vm::NativeProfile>,
    pub(super) previous: Option<crate::vm::NativeSite>,
    pub(super) blocks: usize,
}

#[cfg(yu_aot)]
pub type Entry<'a> = (usize, &'a str, Native, Option<(Link, &'a [usize])>);

#[cfg(yu_aot)]
pub(super) fn at(id: u16) -> VarRef {
    VarRef::new(VarSpace::At, id)
}

#[cfg(yu_aot)]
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
#[allow(clippy::too_many_arguments)]
pub(super) fn cg(
    vm: &mut Vm,
    st: &ExecState,
    id: u32,
    pc: u32,
    id_start: u32,
    id_len: u16,
    idno_start: u32,
    idno_len: u16,
    args_start: u32,
    args_len: u8,
    file_slot: u8,
) -> Option<()> {
    vm.apply_compiled_cg(
        st, id, pc, id_start, id_len, idno_start, idno_len, args_start, args_len, file_slot,
    )
    .then_some(())
}

#[cfg(yu_aot)]
#[allow(clippy::too_many_arguments)]
pub(super) fn cgact(vm: &mut Vm, st: &ExecState, id: u32, pc: u32, index: u32) -> Option<()> {
    vm.apply_compiled_cgact(st, id, pc, index).then_some(())
}

#[cfg(yu_aot)]
pub(super) fn varinfo(vm: &mut Vm, st: &ExecState, id: u32, _pc: u32, index: u32) -> Option<()> {
    vm.apply_compiled_varinfo(st, id, index).then_some(())
}

#[cfg(yu_aot)]
pub(super) fn hit(vm: &mut Vm, opcode: u8) {
    vm.command_hits.add(opcode, 1);
    *vm.fused_commands.as_mut().expect("uncapped execution") += 1;
}

#[cfg(yu_aot)]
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
pub fn start_loop(st: &mut ExecState, pc: u32, end: u32, limit: i64) -> Option<()> {
    if st.loops.len() >= NEST_LIMIT {
        return None;
    }
    st.pc = pc + 1;
    enter_loop(st, pc, end, limit).ok()?;
    Some(())
}

#[cfg(yu_aot)]
pub(super) fn call(
    vm: &mut Vm,
    st: &mut ExecState,
    id: usize,
    pc: u32,
    index: usize,
) -> Option<()> {
    if sp_trace() || st.frames.len() > GOSUB_MAX_CALLS {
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
    let mut values = smallvec::SmallVec::<[(u8, Value); 4]>::new();
    for arg in &vm.compiled[id].as_ref()?.call_args[start..start + usize::from(len)] {
        values.push((arg.idx, vm.eval_call_arg_value(st, id as u32, *arg)?));
    }
    let frame = st.frames.pop()?;
    st.script_id = frame.return_script;
    st.pc = frame.return_pc;
    st.base_a = frame.base_a;
    st.if_stack.truncate(frame.if_depth);
    st.loops.truncate(frame.loop_depth);
    st.clear_caller_ret();
    let caller = st.frames.last_mut().expect("caller");
    for (idx, val) in values {
        caller.set_ret(idx as usize, val);
    }
    st.recycle_frame(frame);
    Some(())
}

#[cfg(yu_aot)]
pub(crate) fn load(vm: &Vm, id: u32) -> Option<(Vec<Op>, ScriptBuilder)> {
    if vm.other.is_some()
        || vm.data_loose
        || !*vm
            .archive_compatible
            .get_or_init(|| archive::abi(vm) == ABI)
    {
        return None;
    }
    let script = vm.tables.script(id)?;
    let (range, fingerprint, digest) = archive_slot(id)?;
    let bytes = include_bytes!(env!("YU_AOT_ARCHIVE")).get(range)?;
    if archive::fingerprint(script) != fingerprint || crate::sysvar_abi::sha256_hex(bytes) != digest
    {
        return None;
    }
    let (mut ops, builder) = archive::decode(bytes, script.group_count())?;
    if builder.windows.len() != script.windows.len() {
        return None;
    }
    if let Some(translations) = &vm.translation {
        for (i, op) in ops.iter_mut().enumerate() {
            let pc = i as u32;
            if translations.has_literals(id, pc)
                || (matches!(op.plan, Plan::Gosub(_)) && translations.has_call(id, pc))
                || (matches!(op.plan, Plan::LoopFill(_) | Plan::TransferRow { .. })
                    && (translations.has_literals(id, pc + 1)
                        || translations.has_literals(id, pc + 2)))
            {
                op.plan = Plan::Generic;
            } else if let Plan::If {
                fused_end_opcode, ..
            } = &mut op.plan
            {
                *fused_end_opcode = 0;
            }
        }
        fuse_if_end_ops(&mut ops);
    }
    Some((ops, builder))
}

#[cfg(yu_aot)]
pub(crate) fn install(
    id: u32,
    ops: &mut [Op],
    builder: &ScriptBuilder,
    rows: &[RowCopy],
) -> Box<[(Dispatch, Op)]> {
    install_entries(entries(id), ops, builder, rows)
}

#[cfg(yu_aot)]
pub fn install_entries(
    entries: &[Entry<'_>],
    ops: &mut [Op],
    builder: &ScriptBuilder,
    rows: &[RowCopy],
) -> Box<[(Dispatch, Op)]> {
    let mut installed = Vec::new();
    let mut invalid = std::collections::BTreeSet::new();
    for &(pc, expected, run, _) in entries {
        let ir = native_block(ops, builder, rows, pc);
        if ir.is_empty() || format!("{ir:?}") != expected {
            invalid.insert(pc);
            continue;
        }
        installed.push((Dispatch::Single(run), ops[pc]));
        ops[pc].plan = Plan::Native((installed.len() - 1) as u32);
        if is_fragmented_loop(&ir) {
            for (start, _) in loop_segments(&ir) {
                let at = pc + start;
                installed.push((Dispatch::Single(run), ops[at]));
                ops[at].plan = Plan::Native((installed.len() - 1) as u32);
            }
        }
    }
    for &(pc, _, _, link) in entries.iter().rev() {
        let Some((run, targets)) = link else { continue };
        if targets.iter().any(|to| invalid.contains(to)) {
            invalid.insert(pc);
        } else if let Plan::Native(index) = ops[pc].plan {
            installed[index as usize].0 = Dispatch::Linked(run);
        }
    }
    installed.into_boxed_slice()
}
