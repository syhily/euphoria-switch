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
    pub(crate) fn run_native_chain(&mut self, st: &mut ExecState) -> (usize, usize) {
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
    ) -> (usize, usize) {
        debug_assert!(self.fused_commands.is_some());
        let before = self.command_hits.total;
        let mut chain = Chain {
            profile: profile.as_deref_mut(),
            ..Chain::default()
        };
        let mut indirect = 0u64;
        let mut inline_planned = 0usize;
        let exit = loop {
            let (script, pc) = (st.script_id, st.pc);
            let Some(Some(table)) = self.compiled.get(script as usize) else {
                break "missing_script";
            };
            let Some(op) = table.ops.get(pc as usize) else {
                break "outside_script";
            };
            let Plan::Native(index) = op.plan else {
                let entry = *op;
                let simple = matches!(
                    entry.plan,
                    Plan::Noop
                        | Plan::ElseAlways
                        | Plan::IfEnd
                        | Plan::LetScalar { .. }
                        | Plan::LetArray { .. }
                        | Plan::ElseCond { .. }
                        | Plan::LetStrLit { .. }
                        | Plan::LetStrParts { .. }
                        | Plan::DeclareStrLit { .. }
                        | Plan::DeclareStrParts { .. }
                        | Plan::LetStrVar { .. }
                        | Plan::DeclareStrVar { .. }
                        | Plan::DeclareFloat { .. }
                ) || matches!(entry.plan, Plan::If { end_pc, .. } if end_pc != 0);
                if !simple || self.command_limit.is_some_and(|limit| self.command_hits.total >= limit) {
                    break match entry.plan {
                        Plan::Generic => "handler",
                        _ => "planned",
                    };
                }
                let var_ok = match entry.plan {
                    Plan::LetScalar { var, .. } | Plan::LetArray { var, .. } => {
                        var.space == yu_model::value::VarSpace::At
                    }
                    Plan::LetStrLit { var, .. }
                    | Plan::LetStrParts { var, .. }
                    | Plan::DeclareStrLit { var, .. }
                    | Plan::DeclareStrParts { var, .. }
                    | Plan::LetStrVar { dst: var, .. }
                    | Plan::DeclareStrVar { dst: var, .. } => var.space == yu_model::value::VarSpace::Dollar,
                    _ => true,
                };
                if !var_ok {
                    break "planned";
                }
                st.pc = pc.wrapping_add(1);
                match self.run_op(st, script, pc, entry) {
                    Ok(Some(crate::task::StepOutcome::Continue)) if self.pending_effects.is_empty() => {
                        self.command_hits.add(entry.opcode, 1);
                        inline_planned += 1;
                        continue;
                    }
                    _ => {
                        st.script_id = script;
                        st.pc = pc;
                        break "planned_inline";
                    }
                }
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
            self.aot_stats.native += (self.command_hits.total - before) - inline_planned as u64;
            self.aot_stats.native_blocks += blocks as u64;
            self.aot_stats.native_chains += 1;
        }
        self.aot_stats.archived += inline_planned as u64;
        (blocks, inline_planned)
    }

    pub(crate) fn bound_runtime(&self, id: u32, opcode: u8) -> Option<Runtime> {
        if self.fused_commands.is_none() || !self.compiled.get(id as usize)?.as_ref()?.from_archive {
            return None;
        }
        RUNTIME.get(opcode as usize).copied().flatten()
    }
}
