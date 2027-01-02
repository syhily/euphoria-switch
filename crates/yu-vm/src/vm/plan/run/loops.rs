use yu_model::value::VarRef;
use yu_model::value::VarSpace;

use crate::Vm;
use crate::VmError;
use crate::task::StepOutcome;
use crate::vm::ExecState;
use crate::vm::handlers::NEST_LIMIT;
use crate::vm::plan::LoopFillValue;
use crate::vm::plan::Plan;
use crate::vm::plan::enter_loop;

impl Vm {
    pub(super) fn run_loop_plan(
        &mut self,
        st: &mut ExecState,
        script_id: u32,
        pc: u32,
        plan: Plan,
    ) -> Result<Option<StepOutcome>, VmError> {
        match plan {
            #[cfg(yu_aot)]
            Plan::Native(index) => {
                let (_, original) = self.plans.compiled[script_id as usize]
                    .as_ref()
                    .expect("compiled script")
                    .native[index as usize];
                self.run_op(st, script_id, pc, original)
            }
            Plan::NumberedLayers(index) => {
                let table = self.plans.compiled[script_id as usize].as_ref().expect("compiled loop");
                let plan = &table.numbered[index as usize];
                let Some(limit) = self.eval_expr_ref(st, script_id, plan.limit) else {
                    return Ok(None);
                };
                if let (Some(extra), Some(host), Some(slot)) = (
                    &mut self.plans.fused_commands,
                    &mut self.hosts.graphics_host,
                    self.store.slot(plan.names),
                ) && let ([len], yu_model::value::SlotData::Str(values), Ok(count)) =
                    (slot.dims.as_slice(), &slot.storage, usize::try_from(limit))
                    && count > 0
                    && count < *len
                    && count < values.len()
                    && st.loops.len() < NEST_LIMIT
                {
                    host.apply_numbered_cg(yu_model::event::NumberedCg {
                        prefix: table.str_bytes(plan.prefix),
                        names: &values[1..=count],
                        suffix: &plan.suffix,
                        slot: plan.slot,
                        frame: self.clock.frame,
                        script: script_id,
                        pc: pc + 1,
                    });
                    *extra += count * 2;
                    st.pc = pc + 3;
                    return Ok(Some(StepOutcome::Continue));
                }
                enter_loop(st, pc, pc + 2, limit)
            }
            Plan::TransferRow {
                src,
                dst,
                src_row,
                dst_row,
                strings,
                count,
                ..
            } => {
                if let Some(extra) = &mut self.plans.fused_commands {
                    let index = |id| {
                        self.store
                            .scalar_int(VarRef::new(VarSpace::At, id))
                            .and_then(|n| usize::try_from(n).ok())
                    };
                    if let (Some(from), Some(to)) = (index(src_row), index(dst_row)) {
                        let space = if strings { VarSpace::Dollar } else { VarSpace::At };
                        if st.loops.len() < NEST_LIMIT
                            && self.store.transfer_row(
                                VarRef::new(space, src),
                                from,
                                VarRef::new(space, dst),
                                to,
                                count as usize,
                            )
                        {
                            *extra += count as usize * 2;
                            st.pc = pc + 3;
                            return Ok(Some(StepOutcome::Continue));
                        }
                    }
                }
                enter_loop(st, pc, pc + 2, i64::from(count))
            }
            Plan::RowCopy(index) => {
                let table = self.plans.compiled[script_id as usize].as_ref().expect("compiled loop");
                let row = &table.row_copies[index as usize];
                if let Some(extra) = &mut self.plans.fused_commands
                    && st.loops.len() < NEST_LIMIT
                    && row.apply(&mut self.store)
                {
                    let body = &table.ops[pc as usize + 1..=row.end_pc as usize];
                    *extra += body.len() * row.count as usize;
                    st.pc = row.end_pc + 1;
                    return Ok(Some(StepOutcome::Continue));
                }
                enter_loop(st, pc, row.end_pc, i64::from(row.count))
            }
            Plan::LoopFill(idx) => {
                let plan = self.plans.compiled[script_id as usize]
                    .as_ref()
                    .expect("script compiled")
                    .loop_fills[idx as usize];
                let Some(limit) = self.eval_expr_ref(st, script_id, plan.limit) else {
                    return Ok(None);
                };
                if self.plans.fused_commands.is_none() {
                    return enter_loop(st, pc, pc + 2, limit);
                }
                if st.loops.len() >= NEST_LIMIT || limit < 0 {
                    return Ok(None);
                }
                if limit == 0 {
                    st.pc = pc + 3;
                    return Ok(Some(StepOutcome::Continue));
                }
                let Some(first) = 1i64.checked_add(i64::from(plan.lc_offset)) else {
                    return Ok(None);
                };
                let (Ok(start), Ok(count)) = (usize::try_from(first), usize::try_from(limit)) else {
                    return Ok(None);
                };
                let row = match plan.row {
                    Some(row_expr) => {
                        let Some(row) = self.eval_expr_ref(st, script_id, row_expr) else {
                            return Ok(None);
                        };
                        let Ok(row) = usize::try_from(row) else {
                            return Ok(None);
                        };
                        Some(row)
                    }
                    None => None,
                };
                let table = self.plans.compiled[script_id as usize]
                    .as_ref()
                    .expect("script compiled");
                let ok = match plan.value {
                    LoopFillValue::Int(v) => match row {
                        None => self.store.fill_1d_int(plan.var, start, count, v),
                        Some(row) => self.store.fill_2d_row_int(plan.var, row, start, count, v),
                    },
                    LoopFillValue::Affine { slope, intercept } => match row {
                        None => self.store.fill_1d_int_affine(plan.var, start, count, slope, intercept),
                        Some(row) => self
                            .store
                            .fill_2d_row_int_affine(plan.var, row, start, count, slope, intercept),
                    },
                    LoopFillValue::Str(span) => {
                        let bytes = table.str_bytes(span);
                        match row {
                            None => self.store.fill_1d_str(plan.var, start, count, bytes),
                            Some(row) => self.store.fill_2d_row_str(plan.var, row, start, count, bytes),
                        }
                    }
                };
                if !ok {
                    return Ok(None);
                }
                st.pc = pc + 3;
                Ok(Some(StepOutcome::Continue))
            }
            Plan::Shift { var, pos, push } => {
                if self.plans.fused_commands.is_none() {
                    return Ok(None);
                }
                let Some(index) = self.store.scalar_int(VarRef::new(VarSpace::At, pos)) else {
                    return Ok(None);
                };
                self.store.shift_1d(var, index.max(0) as usize, push)?;
                Ok(Some(StepOutcome::Continue))
            }
            _ => Ok(None),
        }
    }
}
