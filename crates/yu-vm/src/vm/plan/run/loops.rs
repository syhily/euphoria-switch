use crate::VarRef;
use crate::VarSpace;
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
                let (_, original) = self.compiled[script_id as usize]
                    .as_ref()
                    .expect("compiled script")
                    .native[index as usize];
                self.run_op(st, script_id, pc, original)
            }
            Plan::NumberedLayers(index) => {
                let table = self.compiled[script_id as usize].as_ref().expect("compiled loop");
                let plan = &table.numbered[index as usize];
                let Some(limit) = self.eval_expr_ref(st, script_id, plan.limit) else {
                    return Ok(None);
                };
                if let (Some(extra), Some(host), Some(slot)) = (
                    &mut self.fused_commands,
                    &mut self.graphics_host,
                    self.store.slot(plan.names),
                ) {
                    if let ([len], crate::value::SlotData::Str(values), Ok(count)) =
                        (slot.dims.as_slice(), &slot.storage, usize::try_from(limit))
                    {
                        if count > 0 && count < *len && count < values.len() && st.loops.len() < NEST_LIMIT {
                            host.apply_numbered_cg(crate::event::NumberedCg {
                                prefix: table.str_bytes(plan.prefix),
                                names: &values[1..=count],
                                suffix: &plan.suffix,
                                slot: plan.slot,
                                frame: self.frame,
                                script: script_id,
                                pc: pc + 1,
                            });
                            for op in &table.ops[pc as usize + 1..=pc as usize + 2] {
                                self.command_hits.add(op.opcode, count as u64);
                            }
                            *extra += count * 2;
                            st.pc = pc + 3;
                            return Ok(Some(StepOutcome::Continue));
                        }
                    }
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
                assign,
                end,
            } => {
                if let Some(extra) = &mut self.fused_commands {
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
                            for opcode in [assign, end] {
                                self.command_hits.add(opcode, count as u64);
                            }
                            *extra += count as usize * 2;
                            st.pc = pc + 3;
                            return Ok(Some(StepOutcome::Continue));
                        }
                    }
                }
                enter_loop(st, pc, pc + 2, i64::from(count))
            }
            Plan::RowCopy(index) => {
                let table = self.compiled[script_id as usize].as_ref().expect("compiled loop");
                let row = &table.row_copies[index as usize];
                if let Some(extra) = &mut self.fused_commands {
                    if st.loops.len() < NEST_LIMIT && row.apply(&mut self.store) {
                        let body = &table.ops[pc as usize + 1..=row.end_pc as usize];
                        for op in body {
                            self.command_hits.add(op.opcode, row.count as u64);
                        }
                        *extra += body.len() * row.count as usize;
                        st.pc = row.end_pc + 1;
                        return Ok(Some(StepOutcome::Continue));
                    }
                }
                enter_loop(st, pc, row.end_pc, i64::from(row.count))
            }
            Plan::LoopFill(idx) => {
                let plan = self.compiled[script_id as usize]
                    .as_ref()
                    .expect("script compiled")
                    .loop_fills[idx as usize];
                let Some(limit) = self.eval_expr_ref(st, script_id, plan.limit) else {
                    return Ok(None);
                };
                if self.fused_commands.is_none() {
                    return enter_loop(st, pc, pc + 2, limit);
                }
                if st.loops.len() >= NEST_LIMIT || limit < 0 {
                    return Ok(None);
                }
                if limit == 0 {
                    self.command_hits.add(plan.loopend_opcode, 1);
                    st.pc = pc + 3;
                    return Ok(Some(StepOutcome::Continue));
                }
                let Some(first) = 1i64.checked_add(i64::from(plan.lc_offset)) else {
                    return Ok(None);
                };
                let (Ok(start), Ok(count)) = (usize::try_from(first), usize::try_from(limit)) else {
                    return Ok(None);
                };
                let ok = match (plan.row, plan.value) {
                    (None, LoopFillValue::Int(v)) => self.store.fill_1d_int(plan.var, start, count, v),
                    (None, LoopFillValue::Str(span)) => {
                        let table = self.compiled[script_id as usize].as_ref().expect("script compiled");
                        self.store.fill_1d_str(plan.var, start, count, table.str_bytes(span))
                    }
                    (Some(row_expr), LoopFillValue::Int(v)) => {
                        let Some(row) = self.eval_expr_ref(st, script_id, row_expr) else {
                            return Ok(None);
                        };
                        let Ok(row) = usize::try_from(row) else {
                            return Ok(None);
                        };
                        self.store.fill_2d_row_int(plan.var, row, start, count, v)
                    }
                    (Some(row_expr), LoopFillValue::Str(span)) => {
                        let Some(row) = self.eval_expr_ref(st, script_id, row_expr) else {
                            return Ok(None);
                        };
                        let Ok(row) = usize::try_from(row) else {
                            return Ok(None);
                        };
                        let table = self.compiled[script_id as usize].as_ref().expect("script compiled");
                        self.store
                            .fill_2d_row_str(plan.var, row, start, count, table.str_bytes(span))
                    }
                };
                if !ok {
                    return Ok(None);
                }
                self.command_hits.add(plan.let_opcode, count as u64);
                self.command_hits.add(plan.loopend_opcode, count as u64);
                st.pc = pc + 3;
                Ok(Some(StepOutcome::Continue))
            }
            Plan::Shift { var, pos, push } => {
                if self.fused_commands.is_none() {
                    return Ok(None);
                }
                let Some(index) = self.store.scalar_int(VarRef::new(VarSpace::At, pos)) else {
                    return Ok(None);
                };
                self.varact_calls = self.varact_calls.saturating_add(1);
                self.store.shift_1d(var, index.max(0) as usize, push)?;
                Ok(Some(StepOutcome::Continue))
            }
            _ => Ok(None),
        }
    }
}
