use super::*;
impl Vm {
    #[inline(always)]
    pub(crate) fn run_op(
        &mut self,
        st: &mut ExecState,
        script_id: u32,
        pc: u32,
        op: Op,
    ) -> Result<Option<StepOutcome>, VmError> {
        match op.plan {
            Plan::Generic => Ok(None),
            Plan::Noop => Ok(Some(StepOutcome::Continue)),
            Plan::IfEnd => {
                if st.if_stack.pop().is_none() {
                    return Err(diag::fatal(
                        code::rt::CMD_WINDOWS,
                        Boundary::Script,
                        format!("IFEND without a matching IF (s{script_id} pc={pc})"),
                    )
                    .into());
                }
                st.base_a = st.if_stack.len() as u8;
                Ok(Some(StepOutcome::Continue))
            }
            Plan::IfBlend => {
                let top = *st.if_stack.last().ok_or_else(|| {
                    diag::fatal(
                        code::rt::CMD_WINDOWS,
                        Boundary::Script,
                        "IFBLEND without a matching IF",
                    )
                })?;
                st.pc = top.end_pc;
                Ok(Some(StepOutcome::Continue))
            }
            Plan::LoopEnd => {
                let Some(top) = st.loops.last().copied() else {
                    return Err(diag::fatal(
                        code::rt::CMD_WINDOWS,
                        Boundary::Script,
                        format!("LOOPEND without a matching LOOP (s{script_id} pc={pc})"),
                    )
                    .into());
                };
                let counter = top.counter + 1;
                if crate::vm::loop_continues(top.limit, counter) {
                    if let Some(f) = st.loops.last_mut() {
                        f.counter = counter;
                    }
                    if st.if_stack.len() > top.if_depth {
                        st.if_stack.truncate(top.if_depth);
                    }
                    st.base_a = top.base_a;
                    st.pc = top.body_pc;
                } else {
                    st.loops.pop();
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::ElseAlways => {
                if st.if_stack.is_empty() {
                    return Err(diag::fatal(
                        code::rt::CMD_WINDOWS,
                        Boundary::Script,
                        "ELSE without a matching IF (engine-family error)",
                    )
                    .into());
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::If {
                cond,
                else_pc,
                end_pc,
                fused_end_opcode,
            } => {
                let Some(truthy) = self.eval_expr_ref(st, script_id, cond).map(|v| v != 0) else {
                    return Ok(None);
                };
                if !truthy
                    && skip_fused_if_end(
                        st,
                        &mut self.command_hits,
                        &mut self.fused_commands,
                        end_pc,
                        fused_end_opcode,
                    )
                {
                    return Ok(Some(StepOutcome::Continue));
                }
                if st.if_stack.len() >= NEST_LIMIT {
                    return Err(
                        crate::task::nesting_error("IF", st.if_stack.len(), NEST_LIMIT).into(),
                    );
                }
                st.if_stack.push(IfFrame {
                    entry_pc: pc,
                    end_pc,
                    base_a: st.base_a,
                    loop_depth: st.loops.len(),
                });
                st.base_a = st.if_stack.len() as u8;
                if truthy {
                    return Ok(Some(StepOutcome::Continue));
                }
                let to = if else_pc != 0 { else_pc } else { end_pc };
                if to == 0 {
                    return Err(diag::fatal(
                        code::rt::CMD_WINDOWS,
                        Boundary::Script,
                        "the IF false-branch target is 0 (neither an ELSE target nor an exit was given)",
                    )
                    .into());
                }
                st.pc = to;
                Ok(Some(StepOutcome::Continue))
            }
            Plan::ElseCond { cond, next_pc } => {
                let top = *st.if_stack.last().ok_or_else(|| {
                    diag::fatal(
                        code::rt::CMD_WINDOWS,
                        Boundary::Script,
                        "ELSE without a matching IF (engine-family error)",
                    )
                })?;
                let Some(truthy) = self.eval_expr_ref(st, script_id, cond).map(|v| v != 0) else {
                    return Ok(None);
                };
                if !truthy {
                    st.pc = if next_pc != 0 { next_pc } else { top.end_pc };
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::LoopInf { end_pc } => {
                if st.loops.len() >= NEST_LIMIT {
                    return Err(
                        crate::task::nesting_error("LOOP", st.loops.len(), NEST_LIMIT).into(),
                    );
                }
                st.loops.push(LoopFrame {
                    body_pc: pc + 1,
                    end_pc,
                    limit: -1,
                    counter: 1,
                    if_depth: st.if_stack.len(),
                    base_a: st.base_a,
                });
                Ok(Some(StepOutcome::Continue))
            }
            Plan::Loop { limit, end_pc } => {
                let Some(limit) = self.eval_expr_ref(st, script_id, limit) else {
                    return Ok(None);
                };
                enter_loop(st, pc, end_pc, limit)
            }
            Plan::LetScalar {
                var,
                op: compound_op,
                value,
            } => {
                let Some(v) = self.eval_expr_ref(st, script_id, value) else {
                    return Ok(None);
                };
                if !self.store.write_scalar_int_op(var, compound_op, v) {
                    return Ok(None);
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::DeclareInt { var, init } => {
                let Some(v) = self.eval_expr_ref(st, script_id, init) else {
                    return Ok(None);
                };
                self.store.reset_scalar_int(var, v);
                Ok(Some(StepOutcome::Continue))
            }
            _ => self.run_complex_op(st, script_id, pc, op),
        }
    }

    pub(crate) fn run_complex_op(
        &mut self,
        st: &mut ExecState,
        script_id: u32,
        pc: u32,
        op: Op,
    ) -> Result<Option<StepOutcome>, VmError> {
        match op.plan {
            #[cfg(yu_aot)]
            Plan::Native(index) => {
                let (_, original) = self.compiled[script_id as usize]
                    .as_ref()
                    .expect("compiled script")
                    .native[index as usize];
                self.run_op(st, script_id, pc, original)
            }
            Plan::NumberedLayers(index) => {
                let table = self.compiled[script_id as usize]
                    .as_ref()
                    .expect("compiled loop");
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
                        if count > 0
                            && count < *len
                            && count < values.len()
                            && st.loops.len() < NEST_LIMIT
                        {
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
                        let space = if strings {
                            VarSpace::Dollar
                        } else {
                            VarSpace::At
                        };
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
                let table = self.compiled[script_id as usize]
                    .as_ref()
                    .expect("compiled loop");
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
                let (Ok(start), Ok(count)) = (usize::try_from(first), usize::try_from(limit))
                else {
                    return Ok(None);
                };
                let ok = match (plan.row, plan.value) {
                    (None, LoopFillValue::Int(v)) => {
                        self.store.fill_1d_int(plan.var, start, count, v)
                    }
                    (None, LoopFillValue::Str(span)) => {
                        let table = self.compiled[script_id as usize]
                            .as_ref()
                            .expect("script compiled");
                        self.store
                            .fill_1d_str(plan.var, start, count, table.str_bytes(span))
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
                        let table = self.compiled[script_id as usize]
                            .as_ref()
                            .expect("script compiled");
                        self.store.fill_2d_row_str(
                            plan.var,
                            row,
                            start,
                            count,
                            table.str_bytes(span),
                        )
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
            Plan::LetArray {
                var,
                dims,
                op: compound_op,
                code_len,
                code_start,
            } => {
                let mut stack = [0i64; EVAL_STACK_CAP];
                let Some(sp) =
                    self.eval_expr_stack(st, script_id, code_start, code_len, &mut stack)
                else {
                    return Ok(None);
                };
                let d = usize::from(dims);
                if sp != d + 1 {
                    return Ok(None);
                }
                if !self
                    .store
                    .write_array_int_op(var, &stack[..d], compound_op, stack[d])
                {
                    return Ok(None);
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::LetStrLit { var, span } => {
                let Some(table) = self
                    .compiled
                    .get(script_id as usize)
                    .and_then(Option::as_ref)
                else {
                    return Ok(None);
                };
                let bytes = table.str_bytes(span);
                if !self.store.write_scalar_str(var, bytes) {
                    return Ok(None);
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::LetStrVar { dst, src } => {
                if !self.store.copy_scalar_str(dst, src) {
                    return Ok(None);
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::LetStrParts { var, start, len } => {
                let mut scratch = std::mem::take(&mut self.str_scratch);
                let ok = self.eval_str_parts_into(st, script_id, start, len, &mut scratch)
                    && self.store.write_scalar_str(var, &scratch);
                self.str_scratch = scratch;
                if !ok {
                    return Ok(None);
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::DeclareFloat { var, pool_idx } => {
                let bits = self.compiled[script_id as usize]
                    .as_ref()
                    .expect("script compiled")
                    .ints[pool_idx as usize] as u64;
                self.store.reset_scalar_float(var, f64::from_bits(bits));
                Ok(Some(StepOutcome::Continue))
            }
            Plan::DeclareStrLit { var, span } => {
                let Some(table) = self
                    .compiled
                    .get(script_id as usize)
                    .and_then(Option::as_ref)
                else {
                    return Ok(None);
                };
                let bytes = table.str_bytes(span);
                self.store.reset_scalar_str(var, bytes);
                Ok(Some(StepOutcome::Continue))
            }
            Plan::DeclareStrVar { dst, src } => {
                if !self.store.reset_scalar_str_from(dst, src) {
                    return Ok(None);
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::DeclareStrParts { var, start, len } => {
                let mut scratch = std::mem::take(&mut self.str_scratch);
                let ok = self.eval_str_parts_into(st, script_id, start, len, &mut scratch);
                if ok {
                    self.store.reset_scalar_str(var, &scratch);
                }
                self.str_scratch = scratch;
                if !ok {
                    return Ok(None);
                }
                Ok(Some(StepOutcome::Continue))
            }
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
                    st, script_id, pc, id_start, id_len, idno_start, idno_len, args_start,
                    args_len, file_slot,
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
                let (frame_if_depth, frame_loop_depth) = st
                    .frames
                    .last()
                    .map(|f| (f.if_depth, f.loop_depth))
                    .unwrap_or((0, 0));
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
                if self.other.is_some() || sp_trace() {
                    return Ok(None);
                }
                let plan = self.compiled[script_id as usize]
                    .as_ref()
                    .expect("script compiled")
                    .calls[call_idx as usize];
                let mut frame = st.alloc_frame(st.script_id, st.pc, st.base_a);
                if plan.args_len > 0 {
                    let start = plan.args_start as usize;
                    let end = start + usize::from(plan.args_len);
                    for i in start..end {
                        let arg = self.compiled[script_id as usize]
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
                    return Err(crate::task::nesting_error(
                        "GOSUB",
                        st.frames.len() - 1,
                        GOSUB_MAX_CALLS,
                    )
                    .into());
                }
                frame.if_depth = st.if_stack.len();
                frame.loop_depth = st.loops.len();
                st.frames.push(frame);
                let base_a = st.base_a;
                self.fast_jump(st, plan.target.script_id, plan.target.pc, base_a)?;
                Ok(Some(StepOutcome::Continue))
            }
            Plan::Return {
                rets_start,
                rets_len,
            } => {
                if self.other.is_some() {
                    return Ok(None);
                }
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
                let mut rets = std::mem::take(&mut self.call_ret_scratch);
                rets.clear();
                let start = rets_start as usize;
                let end = start + usize::from(rets_len);
                let mut ok = true;
                for i in start..end {
                    let arg = self.compiled[script_id as usize]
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
                    self.call_ret_scratch = rets;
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
                self.call_ret_scratch = rets;
                st.recycle_frame(frame);
                self.fast_jump(st, return_script, return_pc, base_a)?;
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
            Plan::VarInfo(index) => {
                if self.apply_compiled_varinfo(st, script_id, index) {
                    Ok(Some(StepOutcome::Continue))
                } else {
                    Ok(None)
                }
            }
            _ => unreachable!("handled by run_op"),
        }
    }
}
