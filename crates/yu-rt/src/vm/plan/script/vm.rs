use super::*;
impl Vm {
    pub(crate) fn lower_script(&self, script_id: u32) -> (Vec<Op>, ScriptBuilder) {
        let count = self
            .tables
            .script(script_id)
            .map_or(0, ScriptFile::group_count);
        let mut builder = ScriptBuilder::new();
        let mut ops = Vec::with_capacity(count);
        if let Some(script) = self.tables.script(script_id) {
            for pc in 0..count {
                ops.push(self.compile_op_in(script, script_id, pc as u32, &mut builder));
            }
        }
        fuse_if_end_ops(&mut ops);
        (ops, builder)
    }

    pub(crate) fn compile_script(&mut self, script_id: u32) -> CompiledScript {
        #[cfg(yu_aot)]
        let archived = aot::load(self, script_id);
        #[cfg(not(yu_aot))]
        let archived = None;
        let from_archive = archived.is_some();
        if from_archive {
            self.aot_stats.loaded_scripts += 1;
        } else {
            self.aot_stats.lowered_scripts += 1;
        }
        let (mut ops, builder) = archived.unwrap_or_else(|| self.lower_script(script_id));
        let count = ops.len();
        let mut row_copies = Vec::new();
        let mut numbered = Vec::new();
        for pc in 0..ops.len() {
            if let Some(plan) = numbered_layers(&ops, &builder, pc) {
                ops[pc].plan = Plan::NumberedLayers(numbered.len() as u32);
                numbered.push(plan);
            } else if let Some(plan) = row_copy_plan(&ops, &builder.exprs, pc) {
                ops[pc].plan = Plan::RowCopy(row_copies.len() as u32);
                row_copies.push(plan);
            }
        }
        #[cfg(yu_aot)]
        let native = if from_archive {
            aot::install(script_id, &mut ops, &builder, &row_copies)
        } else {
            Box::default()
        };
        let mut direct = Vec::new();
        if self.other.is_none() {
            for op in &mut ops {
                let expr = match &mut op.plan {
                    Plan::LetScalar { value, .. } => value,
                    Plan::DeclareInt { init, .. } => init,
                    Plan::If { cond, .. } | Plan::ElseCond { cond, .. } => cond,
                    _ => continue,
                };
                if let ExprRef::Code { start, len } = *expr {
                    let start = start as usize;
                    if let Some(simple) =
                        DirectExpr::lower(&builder.exprs[start..start + len as usize])
                    {
                        *expr = ExprRef::Direct(direct.len() as u32);
                        direct.push(simple);
                    }
                }
            }
        }
        CompiledScript {
            from_archive,
            windows: builder.windows,
            #[cfg(yu_aot)]
            native,
            direct: direct.into_boxed_slice(),
            row_copies: row_copies.into_boxed_slice(),
            numbered: numbered.into_boxed_slice(),
            ops: ops.into_boxed_slice(),
            exprs: builder.exprs.into_boxed_slice(),
            ints: builder.ints.into_boxed_slice(),
            strs: builder.strs.into_boxed_slice(),
            str_spans: builder.str_spans.into_boxed_slice(),
            str_parts: builder.str_parts.into_boxed_slice(),
            calls: builder.calls.into_boxed_slice(),
            call_args: builder.call_args.into_boxed_slice(),
            cg_args: builder.cg_args.into_boxed_slice(),
            cgacts: builder.cgacts.into_boxed_slice(),
            varinfos: builder.varinfos.into_boxed_slice(),
            loop_fills: builder.loop_fills.into_boxed_slice(),
            cmds: std::iter::repeat_with(|| None).take(count).collect(),
            failed: FxHashMap::default(),
        }
    }

    pub(crate) fn compile_op_in(
        &self,
        script: &ScriptFile,
        script_id: u32,
        pc: u32,
        builder: &mut ScriptBuilder,
    ) -> Op {
        let mut op = Op::GENERIC;
        let Some(group) = script.group(pc as usize) else {
            return op;
        };
        op.opcode = group.opcode;
        let Some(kind) = self.handler_of.get(usize::from(group.opcode)).copied() else {
            return op;
        };
        if self
            .translation
            .as_ref()
            .is_some_and(|table| table.has_literals(script_id, pc))
        {
            return op;
        }
        let windows = script.group_windows(pc as usize);
        let payload = |w: &WindowRec| -> Option<&[u8]> { script.window_payload(w) };
        op.plan = match kind {
            HandlerKind::Noop => Plan::Noop,
            HandlerKind::Ifend => Plan::IfEnd,
            HandlerKind::Ifblend => Plan::IfBlend,
            HandlerKind::Loopend => Plan::LoopEnd,
            HandlerKind::If if windows.len() >= 3 => self
                .compile_expr_payload(payload(&windows[0]), builder)
                .map(|cond| Plan::If {
                    cond,
                    else_pc: windows[1].length,
                    end_pc: windows[2].length,
                    fused_end_opcode: 0,
                })
                .unwrap_or(Plan::Generic),
            HandlerKind::Else => {
                if windows.is_empty() {
                    Plan::Noop
                } else if windows.len() >= 3 {
                    if windows[0].length == 0 {
                        Plan::ElseAlways
                    } else {
                        self.compile_expr_payload(payload(&windows[0]), builder)
                            .map(|cond| Plan::ElseCond {
                                cond,
                                next_pc: windows[1].length,
                            })
                            .unwrap_or(Plan::Generic)
                    }
                } else {
                    Plan::Generic
                }
            }
            HandlerKind::Loop if windows.len() >= 2 => {
                if windows[0].length == 0 {
                    Plan::LoopInf {
                        end_pc: windows[1].length,
                    }
                } else if let Some(limit) = self.compile_expr_payload(payload(&windows[0]), builder)
                {
                    let end_pc = windows[1].length;
                    self.compile_loop_fill(script, script_id, pc, end_pc, limit, builder)
                        .unwrap_or(Plan::Loop { limit, end_pc })
                } else {
                    Plan::Generic
                }
            }
            HandlerKind::Let if windows.len() == 2 => self
                .compile_let(
                    payload(&windows[0]),
                    (windows[0].slot >> 8) as u8,
                    payload(&windows[1]),
                    builder,
                )
                .unwrap_or(Plan::Generic),
            HandlerKind::Declare if !windows.is_empty() => self
                .compile_declare(group.opcode, windows, script, builder)
                .unwrap_or(Plan::Generic),
            HandlerKind::Domain(Domain::Graphics)
                if self
                    .tables
                    .boot
                    .yscm
                    .command(group.opcode)
                    .is_some_and(|d| matches!(d.name.as_str(), "CG" | "CGACT"))
                    && !windows.is_empty() =>
            {
                if self
                    .tables
                    .boot
                    .yscm
                    .command(group.opcode)
                    .is_some_and(|d| d.name == "CG")
                {
                    self.compile_cg(group.opcode, windows, script, builder)
                } else {
                    self.compile_cgact(group.opcode, windows, script, builder)
                }
                .unwrap_or(Plan::Generic)
            }
            HandlerKind::Go if !windows.is_empty() => (|| {
                let instrs = self.decode_window_strict(payload(&windows[0]))?;
                let name = self.decode_str_literal(&instrs)?;
                if name.is_empty() {
                    return None;
                }
                Some(Plan::Go(self.find_label_target(&name)?))
            })()
            .unwrap_or(Plan::Generic),
            HandlerKind::Gosub if !windows.is_empty() => {
                let call_translated = self
                    .translation
                    .as_ref()
                    .is_some_and(|table| table.has_call(script_id, pc));
                if call_translated {
                    Plan::Generic
                } else {
                    self.compile_gosub(group.opcode, windows, script, builder)
                        .unwrap_or(Plan::Generic)
                }
            }
            HandlerKind::Return => self
                .compile_return(group.opcode, windows, script, builder)
                .unwrap_or(Plan::Generic),
            HandlerKind::Varact => self
                .compile_shift(group.opcode, windows, script)
                .unwrap_or(Plan::Generic),
            HandlerKind::Varinfo => self
                .compile_varinfo(group.opcode, windows, script, builder)
                .unwrap_or(Plan::Generic),
            _ => Plan::Generic,
        };
        op
    }

    pub(crate) fn is_lc_instr(&self, ins: &RawInstr) -> bool {
        ins.op == 0x48
            && var_of_instr(ins).is_some_and(|v| {
                v.id < self.sys_count
                    && self
                        .tables
                        .boot
                        .sysvars
                        .get(v.id)
                        .is_some_and(|d| d.name == "_LC")
            })
    }

    pub(crate) fn parse_lc_index(&self, instrs: &[RawInstr]) -> Option<i32> {
        match instrs {
            [a] if self.is_lc_instr(a) => Some(0),
            [a, b, op] if self.is_lc_instr(a) && op.op == 0x2b => {
                let Value::Int(v) = crate::expr::const_value_instrs(std::slice::from_ref(b))?
                else {
                    return None;
                };
                i32::try_from(v).ok()
            }
            [a, b, op] if self.is_lc_instr(a) && op.op == 0x2d => {
                let Value::Int(v) = crate::expr::const_value_instrs(std::slice::from_ref(b))?
                else {
                    return None;
                };
                i32::try_from(v.checked_neg()?).ok()
            }
            _ => None,
        }
    }

    pub(crate) fn compile_loop_fill(
        &self,
        script: &ScriptFile,
        script_id: u32,
        pc: u32,
        end_pc: u32,
        limit: ExprRef,
        builder: &mut ScriptBuilder,
    ) -> Option<Plan> {
        if end_pc != pc.checked_add(2)? {
            return None;
        }
        let body_pc = pc + 1;
        let let_group = script.group(body_pc as usize)?;
        let end_group = script.group(end_pc as usize)?;
        if self.handler_of.get(usize::from(let_group.opcode)).copied() != Some(HandlerKind::Let)
            || self.handler_of.get(usize::from(end_group.opcode)).copied()
                != Some(HandlerKind::Loopend)
        {
            return None;
        }
        if let Some(table) = self.translation.as_ref() {
            if table.has_literals(script_id, body_pc) || table.has_literals(script_id, end_pc) {
                return None;
            }
        }
        let let_windows = script.group_windows(body_pc as usize);
        if let_windows.len() != 2 || (let_windows[0].slot >> 8) != 0 {
            return None;
        }
        let lhs_instrs = self.decode_window_strict(script.window_payload(&let_windows[0]))?;
        let (first, rest) = lhs_instrs.split_first()?;
        if !matches!(first.op, 0x56 | 0x76) {
            return None;
        }
        let var = var_of_instr(first)?;
        if !self.plain_var(var) {
            return None;
        }
        let body = match rest.last() {
            Some(last) if last.op == 0x29 => &rest[..rest.len() - 1],
            _ => rest,
        };

        let mut comma_pos: Option<usize> = None;
        let mut depth = 0usize;
        for (i, ins) in body.iter().enumerate() {
            match ins.op {
                0x56 | 0x76 => depth += 1,
                0x29 => depth = depth.saturating_sub(1),
                0x2c if depth == 0 => {
                    if comma_pos.is_some() {
                        return None;
                    }
                    comma_pos = Some(i);
                }
                _ => {}
            }
        }

        let mark = builder.checkpoint();
        let (row, lc_part) = match comma_pos {
            None => (None, body),
            Some(pos) => {
                let row_instrs = &body[..pos];
                let mentions_lc_or_var = row_instrs
                    .iter()
                    .any(|ins| self.is_lc_instr(ins) || var_of_instr(ins) == Some(var));
                if mentions_lc_or_var {
                    return None;
                }
                let Some(row_expr) = self.compile_expr_instrs(row_instrs, builder) else {
                    builder.rollback(mark);
                    return None;
                };
                (Some(row_expr), &body[pos + 1..])
            }
        };

        let Some(lc_offset) = self.parse_lc_index(lc_part) else {
            builder.rollback(mark);
            return None;
        };

        let Some(rhs_instrs) = self.decode_window_strict(script.window_payload(&let_windows[1]))
        else {
            builder.rollback(mark);
            return None;
        };
        if let (
            ExprRef::Const(count @ 1..),
            Some(ExprRef::Var(dst_row)),
            0,
            [array, index, comma, column, close],
        ) = (limit, row, lc_offset, rhs_instrs.as_slice())
        {
            if matches!(array.op, 0x56 | 0x76)
                && index.op == 0x48
                && comma.op == 0x2c
                && self.is_lc_instr(column)
                && close.op == 0x29
            {
                let src = var_of_instr(array)?;
                let src_row = var_of_instr(index)?;
                if src != var
                    && src.space == var.space
                    && self.plain_var(src)
                    && self.plain_var(src_row)
                    && src_row.space == VarSpace::At
                    && dst_row.space == VarSpace::At
                {
                    return Some(Plan::TransferRow {
                        src: src.id,
                        dst: var.id,
                        src_row: src_row.id,
                        dst_row: dst_row.id,
                        strings: var.space == VarSpace::Dollar,
                        count,
                        assign: let_group.opcode,
                        end: end_group.opcode,
                    });
                }
            }
        }
        let value = match var.space {
            VarSpace::At => {
                let v = match rhs_instrs.as_slice() {
                    [a] => match crate::expr::const_value_instrs(std::slice::from_ref(a)) {
                        Some(Value::Int(v)) => Some(v),
                        _ => None,
                    },
                    [a, neg] if neg.op == 0x52 => {
                        match crate::expr::const_value_instrs(std::slice::from_ref(a)) {
                            Some(Value::Int(v)) => Some(v.wrapping_neg()),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                let Some(v) = v else {
                    builder.rollback(mark);
                    return None;
                };
                LoopFillValue::Int(v)
            }
            VarSpace::Dollar => {
                let Some(bytes) = self.decode_str_literal(&rhs_instrs) else {
                    builder.rollback(mark);
                    return None;
                };
                let Some(span) = builder.add_str(&bytes) else {
                    builder.rollback(mark);
                    return None;
                };
                LoopFillValue::Str(span)
            }
            _ => {
                builder.rollback(mark);
                return None;
            }
        };

        let Some(idx) = u32::try_from(builder.loop_fills.len()).ok() else {
            builder.rollback(mark);
            return None;
        };
        builder.loop_fills.push(LoopFillPlan {
            limit,
            var,
            row,
            lc_offset,
            value,
            let_opcode: let_group.opcode,
            loopend_opcode: end_group.opcode,
        });
        Some(Plan::LoopFill(idx))
    }

    pub(crate) fn compile_call_arg(
        &self,
        opcode: u8,
        w: &WindowRec,
        script: &ScriptFile,
        builder: &mut ScriptBuilder,
    ) -> Option<CallArg> {
        let (n, ty) = self.param_plan(opcode, w.kind);
        if !(1..=16).contains(&n) {
            return None;
        }
        let idx = (n - 1) as u8;
        let instrs = self.decode_window_strict(script.window_payload(w))?;
        let expr = match ty {
            ParamTy::Int | ParamTy::Raw => {
                CallArgExpr::Int(self.compile_expr_instrs(&instrs, builder)?)
            }
            ParamTy::Str => {
                if let Some(bytes) = self.decode_str_literal(&instrs) {
                    CallArgExpr::StrLit(builder.add_str(&bytes)?)
                } else if let Some(var) = crate::expr::single_value_var(&instrs) {
                    if var.space == VarSpace::Dollar && var.id >= self.sys_count {
                        CallArgExpr::StrVar(var)
                    } else {
                        return None;
                    }
                } else {
                    let (start, len) = self.compile_str_expr_checked(&instrs, builder)?;
                    CallArgExpr::StrParts { start, len }
                }
            }
            ParamTy::Float => return None,
        };
        Some(CallArg { idx, ty, expr })
    }

    pub(crate) fn compile_gosub(
        &self,
        opcode: u8,
        windows: &[WindowRec],
        script: &ScriptFile,
        builder: &mut ScriptBuilder,
    ) -> Option<Plan> {
        let w0 = self.decode_window_strict(script.window_payload(&windows[0]))?;
        let name = self.decode_str_literal(&w0)?;
        if name.is_empty() {
            return None;
        }
        let target = self.find_label_target(&name)?;
        let mark = builder.checkpoint();
        let args_start = builder.call_args.len();
        for w in &windows[1..] {
            if w.length == 0 {
                continue;
            }
            match self.compile_call_arg(opcode, w, script, builder) {
                Some(arg) => builder.call_args.push(arg),
                None => {
                    builder.call_args.truncate(args_start);
                    builder.rollback(mark);
                    return None;
                }
            }
        }
        let args_len = builder.call_args.len() - args_start;
        if args_len > 16 {
            builder.call_args.truncate(args_start);
            builder.rollback(mark);
            return None;
        }
        let call_idx = u32::try_from(builder.calls.len()).ok()?;
        let args_start_u32 = u32::try_from(args_start).ok()?;
        builder.calls.push(CallPlan {
            target,
            args_start: args_start_u32,
            args_len: args_len as u8,
        });
        Some(Plan::Gosub(call_idx))
    }

    pub(crate) fn compile_return(
        &self,
        opcode: u8,
        windows: &[WindowRec],
        script: &ScriptFile,
        builder: &mut ScriptBuilder,
    ) -> Option<Plan> {
        let mark = builder.checkpoint();
        let rets_start = builder.call_args.len();
        for w in windows {
            if w.length == 0 {
                continue;
            }
            match self.compile_call_arg(opcode, w, script, builder) {
                Some(arg) => builder.call_args.push(arg),
                None => {
                    builder.call_args.truncate(rets_start);
                    builder.rollback(mark);
                    return None;
                }
            }
        }
        let rets_len = builder.call_args.len() - rets_start;
        if rets_len > 16 {
            builder.call_args.truncate(rets_start);
            builder.rollback(mark);
            return None;
        }
        let rets_start_u32 = u32::try_from(rets_start).ok()?;
        Some(Plan::Return {
            rets_start: rets_start_u32,
            rets_len: rets_len as u8,
        })
    }

    pub(crate) fn compile_shift(
        &self,
        opcode: u8,
        windows: &[WindowRec],
        script: &ScriptFile,
    ) -> Option<Plan> {
        let [set, action] = windows else { return None };
        if set.kind != 0 || action.kind < 2 || set.length == 0 || action.length == 0 {
            return None;
        }
        let params = &self.tables.boot.yscm.command(opcode)?.params;
        let push = match params.get(usize::from(action.kind))?.name.as_str() {
            "PUSH" => true,
            "POP" => false,
            _ => return None,
        };
        let var = crate::expr::single_var(&self.decode_window_strict(script.window_payload(set))?)?;
        let pos = crate::expr::single_value_var(
            &self.decode_window_strict(script.window_payload(action))?,
        )?;
        if !self.plain_var(var) || !self.plain_var(pos) || pos.space != VarSpace::At {
            return None;
        }
        Some(Plan::Shift {
            var,
            pos: pos.id,
            push,
        })
    }

    #[inline]
    pub(crate) fn fast_jump(
        &mut self,
        st: &mut ExecState,
        to_script: u32,
        to_pc: u32,
        base_a: u8,
    ) -> Result<(), VmError> {
        let index = to_script as usize;
        let count = match self.compiled.get(index).and_then(Option::as_ref) {
            Some(table) => {
                let count = table.ops.len();
                if let Some(result) = self.other_on_script_loaded(to_script) {
                    result?;
                }
                count
            }
            None => {
                self.ensure_script(to_script)?;
                self.compiled[index]
                    .as_ref()
                    .expect("script compiled above")
                    .ops
                    .len()
            }
        };
        if to_pc as usize >= count {
            return Err(diag::fatal(
                code::rt::LABEL,
                Boundary::Script,
                format!("jump target s{to_script} pc={to_pc} exceeds the script's {count} groups"),
            )
            .into());
        }
        st.script_id = to_script;
        st.pc = to_pc;
        st.base_a = base_a;
        Ok(())
    }
}
