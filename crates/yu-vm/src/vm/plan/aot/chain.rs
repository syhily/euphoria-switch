#[cfg(yu_aot)]
use crate::vm::ExecState;
#[cfg(yu_aot)]
use crate::vm::Vm;
#[cfg(yu_aot)]
use crate::vm::plan::Op;
#[cfg(yu_aot)]
use crate::vm::plan::Plan;
#[cfg(yu_aot)]
use crate::vm::plan::RowCopy;
#[cfg(yu_aot)]
use crate::vm::plan::ScriptBuilder;
#[cfg(yu_aot)]
use crate::vm::plan::aot::ABI;
#[cfg(yu_aot)]
use crate::vm::plan::aot::Link;
#[cfg(yu_aot)]
use crate::vm::plan::aot::Native;
#[cfg(yu_aot)]
use crate::vm::plan::aot::archive_slot;
#[cfg(yu_aot)]
use crate::vm::plan::aot::entries;
#[cfg(yu_aot)]
use crate::vm::plan::aot::is_fragmented_loop;
#[cfg(yu_aot)]
use crate::vm::plan::aot::loop_segments;
#[cfg(yu_aot)]
use crate::vm::plan::aot::native_block;
#[cfg(yu_aot)]
use crate::vm::plan::archive;
#[cfg(yu_aot)]
use crate::vm::plan::fuse_if_end_ops;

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
        if let Some(p) = self.profile.as_deref_mut() {
            Self::record(
                p,
                &mut self.previous,
                (script, pc),
                (!finished).then_some((st.script_id, st.pc)),
            );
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
    fn record(
        p: &mut crate::vm::NativeProfile,
        previous: &mut Option<crate::vm::NativeSite>,
        site: crate::vm::NativeSite,
        partial: Option<crate::vm::NativeSite>,
    ) {
        *p.blocks.entry(site).or_default() += 1;
        if let Some(from) = previous.replace(site) {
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
pub(crate) fn load(vm: &Vm, id: u32) -> Option<(Vec<Op>, ScriptBuilder)> {
    if vm.data_loose || !*vm.archive_compatible.get_or_init(|| archive::abi(vm) == ABI) {
        return None;
    }
    let script = vm.tables.script(id)?;
    let (range, fingerprint, digest) = archive_slot(id)?;
    let bytes = include_bytes!(env!("YU_AOT_ARCHIVE")).get(range)?;
    if archive::fingerprint(script) != fingerprint || yu_model::sysvar_abi::sha256_hex(bytes) != digest {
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
                    && (translations.has_literals(id, pc + 1) || translations.has_literals(id, pc + 2)))
            {
                op.plan = Plan::Generic;
            } else if let Plan::If { fused_end_opcode, .. } = &mut op.plan {
                *fused_end_opcode = 0;
            }
        }
        fuse_if_end_ops(&mut ops);
    }
    Some((ops, builder))
}

#[cfg(yu_aot)]
pub(crate) fn install(id: u32, ops: &mut [Op], builder: &ScriptBuilder, rows: &[RowCopy]) -> Box<[(Dispatch, Op)]> {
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
