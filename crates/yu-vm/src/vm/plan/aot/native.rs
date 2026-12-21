#[cfg(yu_aot)]
use super::RUNTIME;
use crate::vm::ExecState;
use crate::vm::HandlerKind;
use crate::vm::Vm;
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
pub struct NativeChainRun {
    pub blocks: usize,
    pub inline_commands: usize,
    pub early: Option<Result<crate::task::StepOutcome, String>>,
}

#[cfg(yu_aot)]
impl Vm {
    #[inline]
    pub(crate) fn run_native_chain(&mut self, st: &mut ExecState, task: &mut crate::task::TaskNode) -> NativeChainRun {
        if let Some(mut profile) = self.native_profile.take() {
            let run = self.native_chain(st, task, Some(&mut profile));
            self.native_profile = Some(profile);
            run
        } else {
            self.native_chain(st, task, None)
        }
    }

    #[inline(always)]
    pub(super) fn native_chain(
        &mut self,
        st: &mut ExecState,
        task: &mut crate::task::TaskNode,
        mut profile: Option<&mut crate::vm::NativeProfile>,
    ) -> NativeChainRun {
        use crate::task::StepOutcome;

        debug_assert!(self.fused_commands.is_some());
        let before = self.command_hits.total;
        let mut chain = Chain {
            profile: profile.as_deref_mut(),
            ..Chain::default()
        };
        let mut indirect = 0u64;
        let mut inline_commands = 0usize;
        let mut inline_planned_count = 0u64;
        let mut inline_runtime_count = 0u64;
        let mut early = None;
        let exit = loop {
            let (script, pc) = (st.script_id, st.pc);
            if self.command_limit.is_some_and(|limit| self.command_hits.total >= limit) {
                break "limit";
            }
            let Some(Some(table)) = self.compiled.get(script as usize) else {
                break "missing_script";
            };
            let Some(op) = table.ops.get(pc as usize) else {
                break "outside_script";
            };
            let Plan::Native(index) = op.plan else {
                let entry = *op;
                if matches!(entry.plan, Plan::Generic) {
                    let handler = self
                        .handler_of
                        .get(usize::from(entry.opcode))
                        .copied()
                        .unwrap_or(HandlerKind::Unknown);
                    let pure_query_or_info = matches!(
                        handler,
                        HandlerKind::Labelinfo
                            | HandlerKind::Windowinfo
                            | HandlerKind::Menuinfo
                            | HandlerKind::Cginfo
                            | HandlerKind::Loopbreak
                            | HandlerKind::Loopcontinue
                            | HandlerKind::Ifbreak
                            | HandlerKind::Ifcontinue
                            | HandlerKind::Fontinfo
                            | HandlerKind::Math
                    );
                    let graphics_domain = matches!(handler, HandlerKind::Domain(yu_model::event::Domain::Graphics));
                    if (!pure_query_or_info && !graphics_domain)
                        || self.record_events
                        || self.bound_runtime(script, entry.opcode).is_none()
                    {
                        break "handler";
                    }
                    let Ok(cmd) = self.command(script, pc) else {
                        st.script_id = script;
                        st.pc = pc;
                        break "cmd_error";
                    };
                    st.pc = pc.wrapping_add(1);
                    let Some(run) = self.bound_runtime(script, entry.opcode) else {
                        break "handler";
                    };
                    self.aot_stats.runtime += 1;
                    self.record_command(st, &cmd, Vec::new());
                    let result = run(self, st, task, &cmd);
                    self.restore_cmd(script, pc, cmd);
                    inline_commands += 1;
                    inline_runtime_count += 1;
                    match result {
                        Ok(StepOutcome::Continue) if self.pending_effects.is_empty() => continue,
                        Ok(StepOutcome::Continue) => break "inline_effect",
                        Ok(other) => {
                            early = Some(Ok(other));
                            break "inline_yield";
                        }
                        Err(e) => {
                            let (done, out) = self.handle_burst_error((script, pc), e, inline_commands, usize::MAX);
                            if done {
                                early = Some(out);
                                break "inline_error";
                            }
                            continue;
                        }
                    }
                }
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
                        | Plan::LetStrArray { .. }
                        | Plan::DeclareStrLit { .. }
                        | Plan::DeclareStrParts { .. }
                        | Plan::LetStrVar { .. }
                        | Plan::DeclareStrVar { .. }
                        | Plan::DeclareFloat { .. }
                        | Plan::DeclareInt { .. }
                        | Plan::LoopEnd
                        | Plan::LoopInf { .. }
                        | Plan::Loop { .. }
                        | Plan::IfBlend
                ) || matches!(entry.plan, Plan::If { end_pc, .. } if end_pc != 0);
                if !simple {
                    break "planned";
                }
                let var_ok = match entry.plan {
                    Plan::LetScalar { var, .. } | Plan::LetArray { var, .. } => {
                        var.space == yu_model::value::VarSpace::At
                    }
                    Plan::LetStrLit { var, .. }
                    | Plan::LetStrParts { var, .. }
                    | Plan::LetStrArray { var, .. }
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
                    Ok(Some(StepOutcome::Continue)) if self.pending_effects.is_empty() => {
                        self.command_hits.add(entry.opcode, 1);
                        inline_commands += 1;
                        inline_planned_count += 1;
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
        let native_delta =
            (self.command_hits.total - before).saturating_sub(inline_planned_count + inline_runtime_count);
        self.aot_stats.native += native_delta;
        self.aot_stats.archived += inline_planned_count;
        if blocks != 0 {
            if let Some(p) = profile {
                *p.lengths.entry(blocks).or_default() += 1;
                *p.exits.entry(((st.script_id, st.pc), exit)).or_default() += 1;
            }
            self.aot_stats.native_blocks += blocks as u64;
            self.aot_stats.native_chains += 1;
        }
        NativeChainRun {
            blocks,
            inline_commands,
            early,
        }
    }

    pub(crate) fn bound_runtime(&self, id: u32, opcode: u8) -> Option<Runtime> {
        if self.fused_commands.is_none() || !self.compiled.get(id as usize)?.as_ref()?.from_archive {
            return None;
        }
        RUNTIME.get(opcode as usize).copied().flatten()
    }
}
