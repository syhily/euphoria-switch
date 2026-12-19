#[cfg(yu_aot)]
use super::RUNTIME;
#[cfg(yu_aot)]
use crate::vm::ExecState;
#[cfg(yu_aot)]
use crate::vm::Vm;
#[cfg(yu_aot)]
use crate::vm::plan::Plan;
#[cfg(yu_aot)]
use crate::vm::plan::aot::Chain;
#[cfg(yu_aot)]
use crate::vm::plan::aot::Dispatch;
#[cfg(yu_aot)]
use crate::vm::plan::aot::Flow;
#[cfg(yu_aot)]
use crate::vm::plan::aot::Runtime;

#[cfg(yu_aot)]
impl Vm {
    #[inline]
    pub(crate) fn run_native_chain(&mut self, st: &mut ExecState) -> usize {
        if let Some(mut profile) = self.native_profile.take() {
            let blocks = self.native_chain(st, Some(&mut profile));
            self.native_profile = Some(profile);
            blocks
        } else {
            self.native_chain(st, None)
        }
    }

    #[inline(always)]
    pub(super) fn native_chain(
        &mut self,
        st: &mut ExecState,
        mut profile: Option<&mut crate::vm::NativeProfile>,
    ) -> usize {
        debug_assert!(self.fused_commands.is_some());
        let before = self.command_hits.total;
        let mut chain = Chain {
            profile: profile.as_deref_mut(),
            ..Chain::default()
        };
        let mut indirect = 0u64;
        let exit = loop {
            let (script, pc) = (st.script_id, st.pc);
            let Some(Some(table)) = self.compiled.get(script as usize) else {
                break "missing_script";
            };
            let Some(op) = table.ops.get(pc as usize) else {
                break "outside_script";
            };
            let Plan::Native(index) = op.plan else {
                break match op.plan {
                    Plan::Generic => "handler",
                    _ => "planned",
                };
            };
            let opcode = op.opcode;
            indirect += 1;
            let flow = match table.native[index as usize].0 {
                Dispatch::Single(run) => chain.step(self, st, script, pc, opcode, run),
                Dispatch::Linked(run) => run(self, st, &mut chain),
            };
            match flow {
                Flow::Guard => break "guard",
                Flow::Effect => break "effect",
                Flow::Next | Flow::Resume => {}
            }
        };
        let blocks = chain.blocks;
        if indirect != 0 {
            let guards = u64::from(exit == "guard");
            self.aot_stats.native_indirect += indirect;
            self.aot_stats.native_direct += blocks as u64 + guards - indirect;
            self.aot_stats.native_guards += guards;
        }
        if blocks != 0 {
            if let Some(p) = profile {
                *p.lengths.entry(blocks).or_default() += 1;
                *p.exits.entry(((st.script_id, st.pc), exit)).or_default() += 1;
            }
            self.aot_stats.native += self.command_hits.total - before;
            self.aot_stats.native_blocks += blocks as u64;
            self.aot_stats.native_chains += 1;
        }
        blocks
    }

    pub(crate) fn bound_runtime(&self, id: u32, opcode: u8) -> Option<Runtime> {
        if self.fused_commands.is_none() || !self.compiled.get(id as usize)?.as_ref()?.from_archive {
            return None;
        }
        RUNTIME.get(opcode as usize).copied().flatten()
    }
}
