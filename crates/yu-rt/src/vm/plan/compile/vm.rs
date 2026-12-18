use super::*;
impl Vm {
    pub(crate) fn compile_cg(
        &self,
        opcode: u8,
        windows: &[WindowRec],
        script: &ScriptFile,
        builder: &mut ScriptBuilder,
    ) -> Option<Plan> {
        let decl = self.tables.boot.yscm.command(opcode)?;
        let mark = builder.checkpoint();
        let args_start = u32::try_from(builder.cg_args.len()).ok()?;
        let mut id: Option<(u32, u16)> = None;
        let mut idno = (0u32, 0u16);
        let mut file_slot = u8::MAX;
        for w in windows {
            if w.length == 0 {
                continue;
            }
            let name = decl
                .params
                .get(usize::from(w.kind))
                .map(|p| p.name.as_str())
                .filter(|n| !n.is_empty())?;
            let comp = (w.slot >> 8) as u32;
            if comp > 2 {
                builder.rollback(mark);
                return None;
            }
            let instrs = self.decode_window_strict(script.window_payload(w))?;
            match name {
                "ID" => {
                    let (start, len) = self.compile_str_expr_checked(&instrs, builder)?;
                    id = Some((start, u16::from(len)));
                }
                "IDNO" => {
                    idno =
                        self.materialize_expr(self.compile_expr_instrs(&instrs, builder)?, builder)?
                }
                _ => {
                    if name == "FILE" {
                        file_slot = w.kind;
                    }
                    let int_mark = builder.checkpoint();
                    let expr = match self.compile_expr_instrs(&instrs, builder) {
                        Some(e) => CallArgExpr::Int(e),
                        None => {
                            builder.rollback(int_mark);
                            if let Some(bytes) = self.decode_str_literal(&instrs) {
                                CallArgExpr::StrLit(builder.add_str(&bytes)?)
                            } else if let Some(var) = crate::expr::single_value_var(&instrs) {
                                if var.space == VarSpace::Dollar && var.id >= self.sys_count {
                                    CallArgExpr::StrVar(var)
                                } else {
                                    builder.rollback(mark);
                                    return None;
                                }
                            } else {
                                let (start, len) =
                                    self.compile_str_expr_checked(&instrs, builder)?;
                                CallArgExpr::StrParts { start, len }
                            }
                        }
                    };
                    builder.cg_args.push(CgArg {
                        slot: w.kind,
                        comp: comp as u8,
                        expr,
                    });
                }
            }
        }
        let len = builder.cg_args.len() - args_start as usize;
        let Some(args_len) = u8::try_from(len).ok() else {
            builder.rollback(mark);
            return None;
        };
        let (id_start, id_len) = id?;
        Some(Plan::Cg {
            id_start,
            id_len,
            idno_start: idno.0,
            idno_len: idno.1,
            args_start,
            args_len,
            file_slot,
        })
    }

    pub(crate) fn compile_cgact(
        &self,
        opcode: u8,
        windows: &[WindowRec],
        script: &ScriptFile,
        builder: &mut ScriptBuilder,
    ) -> Option<Plan> {
        let decl = self.tables.boot.yscm.command(opcode)?;
        let mark = builder.checkpoint();
        let args_mark = builder.cg_args.len();
        let result = (|| {
            let args_start = u32::try_from(builder.cg_args.len()).ok()?;
            let mut id_starts = [0u32; 4];
            let mut id_lens = [0u16; 4];
            let mut id_slots = [0u8; 4];
            let mut idno_starts = [0u32; 4];
            let mut idno_lens = [0u16; 4];
            let mut idno_slots = [0u8; 4];
            for w in windows {
                if w.length == 0 {
                    continue;
                }
                let name = decl
                    .params
                    .get(usize::from(w.kind))
                    .map(|p| p.name.as_str())
                    .filter(|n| !n.is_empty())?;
                let comp = (w.slot >> 8) as u32;
                if comp > 2 {
                    return None;
                }
                let instrs = self.decode_window_strict(script.window_payload(w))?;
                let id_index = match name {
                    "ID" => Some(0),
                    "ID2" => Some(1),
                    "ID3" => Some(2),
                    "ID4" => Some(3),
                    _ => None,
                };
                if let Some(index) = id_index {
                    if id_lens[index] != 0 {
                        return None;
                    }
                    let (start, len) = self.compile_str_expr_checked(&instrs, builder)?;
                    id_starts[index] = start;
                    id_lens[index] = u16::from(len);
                    id_slots[index] = w.kind;
                    continue;
                }
                let idno_index = match name {
                    "IDNO" => Some(0),
                    "IDNO2" => Some(1),
                    "IDNO3" => Some(2),
                    "IDNO4" => Some(3),
                    _ => None,
                };
                if let Some(index) = idno_index {
                    if idno_lens[index] != 0 {
                        return None;
                    }
                    let (start, len) = self
                        .materialize_expr(self.compile_expr_instrs(&instrs, builder)?, builder)?;
                    idno_starts[index] = start;
                    idno_lens[index] = len;
                    idno_slots[index] = w.kind;
                    continue;
                }
                let int_mark = builder.checkpoint();
                let expr = match self.compile_expr_instrs(&instrs, builder) {
                    Some(e) => CallArgExpr::Int(e),
                    None => {
                        builder.rollback(int_mark);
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
                };
                builder.cg_args.push(CgArg {
                    slot: w.kind,
                    comp: comp as u8,
                    expr,
                });
            }
            if id_lens[0] == 0 {
                return None;
            }
            let args_len = u8::try_from(builder.cg_args.len() - args_start as usize).ok()?;
            let index = u32::try_from(builder.cgacts.len()).ok()?;
            builder.cgacts.push(CgActPlan {
                id_starts,
                id_lens,
                id_slots,
                idno_starts,
                idno_lens,
                idno_slots,
                args_start,
                args_len,
            });
            Some(Plan::CgAct(index))
        })();
        if result.is_none() {
            builder.rollback(mark);
            builder.cg_args.truncate(args_mark);
        }
        result
    }

    pub(crate) fn compile_let(
        &self,
        lhs_payload: Option<&[u8]>,
        compound_op: u8,
        rhs_payload: Option<&[u8]>,
        builder: &mut ScriptBuilder,
    ) -> Option<Plan> {
        if compound_op > 8 {
            return None;
        }
        let lhs_instrs = self.decode_window_strict(lhs_payload)?;
        if let Some(var) = crate::expr::single_var(&lhs_instrs) {
            if !self.plain_var(var) {
                return None;
            }
            if var.space == VarSpace::At {
                let value = self.compile_expr_payload(rhs_payload, builder)?;
                return Some(Plan::LetScalar {
                    var,
                    op: compound_op,
                    value,
                });
            }
            if var.space == VarSpace::Dollar && compound_op == 0 {
                let rhs_instrs = self.decode_window_strict(rhs_payload)?;
                if let Some(bytes) = self.decode_str_literal(&rhs_instrs) {
                    let span = builder.add_str(&bytes)?;
                    return Some(Plan::LetStrLit { var, span });
                }
                if let Some(src) = crate::expr::single_value_var(&rhs_instrs) {
                    if src.space == VarSpace::Dollar && src.id >= self.sys_count {
                        return Some(Plan::LetStrVar { dst: var, src });
                    }
                }
                if let Some((start, len)) = self.compile_str_expr_checked(&rhs_instrs, builder) {
                    return Some(Plan::LetStrParts { var, start, len });
                }
            }
            return None;
        }

        let (first, rest) = lhs_instrs.split_first()?;
        if !matches!(first.op, 0x56 | 0x76) {
            return None;
        }
        let var = var_of_instr(first)?;
        if var.space != VarSpace::At || var.id < self.sys_count {
            return None;
        }
        let body = match rest.last() {
            Some(last) if last.op == 0x29 => &rest[..rest.len() - 1],
            _ => rest,
        };
        let rhs_instrs = self.decode_window_strict(rhs_payload)?;
        let mark = builder.checkpoint();
        let start = builder.exprs.len();
        let dims = match self.compile_rpn_into(body, builder, true) {
            Some(d) => d,
            None => {
                builder.rollback(mark);
                return None;
            }
        };
        if self.compile_rpn_into(&rhs_instrs, builder, false).is_none() {
            builder.rollback(mark);
            return None;
        }
        let len = builder.exprs.len() - start;
        if dims + 1 > EVAL_STACK_CAP {
            builder.rollback(mark);
            return None;
        }
        let code_start = u32::try_from(start).ok();
        let code_len = u16::try_from(len).ok();
        match (code_start, code_len) {
            (Some(code_start), Some(code_len)) => Some(Plan::LetArray {
                var,
                dims: dims as u8,
                op: compound_op,
                code_len,
                code_start,
            }),
            _ => {
                builder.rollback(mark);
                None
            }
        }
    }

    pub(crate) fn compile_declare(
        &self,
        opcode: u8,
        windows: &[WindowRec],
        script: &ScriptFile,
        builder: &mut ScriptBuilder,
    ) -> Option<Plan> {
        let ty = match self
            .tables
            .boot
            .yscm
            .command(opcode)
            .map(|decl| decl.name.as_str())
        {
            Some("INT" | "S_INT") => ElemType::Int,
            Some("FLT" | "S_FLT") => ElemType::Float,
            Some("STR" | "S_STR") => ElemType::Str,
            _ => return None,
        };
        let w0_instrs = self.decode_window_strict(script.window_payload(&windows[0]))?;
        let var = crate::expr::single_var(&w0_instrs)?;
        if !self.plain_var(var) {
            return None;
        }
        let w1 = windows.get(1).filter(|w| w.length > 0);
        match ty {
            ElemType::Int => match w1 {
                None => Some(Plan::DeclareInt {
                    var,
                    init: ExprRef::Const(0),
                }),
                Some(w) => {
                    let instrs = self.decode_window_strict(script.window_payload(w))?;
                    if self.semantics.ref_int_param == RefIntParamMode::SlotId
                        && crate::expr::lvalue_plan(&instrs).is_some()
                    {
                        return None;
                    }
                    let init = self.compile_expr_instrs(&instrs, builder)?;
                    Some(Plan::DeclareInt { var, init })
                }
            },
            ElemType::Float => {
                let value = match w1 {
                    None => 0.0,
                    Some(w) => {
                        let instrs = self.decode_window_strict(script.window_payload(w))?;
                        match crate::expr::const_value_instrs(&instrs)? {
                            Value::Float(v) => v,
                            Value::Int(v) => v as f64,
                            Value::Str(_) => return None,
                        }
                    }
                };
                let pool_idx = u32::try_from(builder.ints.len()).ok()?;
                builder.ints.push(value.to_bits() as i64);
                Some(Plan::DeclareFloat { var, pool_idx })
            }
            ElemType::Str => match w1 {
                None => Some(Plan::DeclareStrLit { var, span: 0 }),
                Some(w) => {
                    let instrs = self.decode_window_strict(script.window_payload(w))?;
                    if let Some(bytes) = self.decode_str_literal(&instrs) {
                        let span = builder.add_str(&bytes)?;
                        return Some(Plan::DeclareStrLit { var, span });
                    }
                    if let Some(src) = crate::expr::single_value_var(&instrs) {
                        if src.space == VarSpace::Dollar && src.id >= self.sys_count {
                            return Some(Plan::DeclareStrVar { dst: var, src });
                        }
                    }
                    if let Some((start, len)) = self.compile_str_expr_checked(&instrs, builder) {
                        return Some(Plan::DeclareStrParts { var, start, len });
                    }
                    None
                }
            },
        }
    }

    pub(crate) fn compile_varinfo(
        &self,
        opcode: u8,
        windows: &[WindowRec],
        script: &ScriptFile,
        builder: &mut ScriptBuilder,
    ) -> Option<Plan> {
        let decl = self.tables.boot.yscm.command(opcode)?;
        let sjis_inert = self.semantics.varinfo_sjis == SjisCodeMode::Inert;
        let utf8_active = self.script_codec == yu_format::Codec::Utf8;

        let mut set: Option<VarRef> = None;
        let mut target: Option<VarRef> = None;
        let mut query: Option<&str> = None;
        let mut int_win: Option<&WindowRec> = None;
        let mut str_win: Option<&WindowRec> = None;
        let mut no_win: Option<&WindowRec> = None;

        for w in windows {
            if w.length == 0 {
                continue;
            }
            match w.kind {
                0 => {
                    let instrs = self.decode_window_strict(script.window_payload(w))?;
                    let var = crate::expr::single_var(&instrs)?;
                    if !self.plain_var(var) {
                        return None;
                    }
                    set = Some(var);
                }
                1 => {
                    let instrs = self.decode_window_strict(script.window_payload(w))?;
                    let var = crate::expr::single_var(&instrs)?;
                    if var.space != VarSpace::At || var.id < self.sys_count {
                        return None;
                    }
                    target = Some(var);
                }
                slot => {
                    let name = decl
                        .params
                        .get(usize::from(slot))
                        .map(|p| p.name.as_str())?;
                    match name {
                        "INT" => int_win = Some(w),
                        "STR" => str_win = Some(w),
                        "NO" => no_win = Some(w),
                        "FLT" | "NO2" => return None,
                        _ => {
                            let is_helper = (name == "UTF8CODE" && !utf8_active)
                                || (sjis_inert && name == "SJISCODE");
                            let instrs = self.decode_window_strict(script.window_payload(w))?;
                            let Value::Int(n) = crate::expr::const_value_instrs(&instrs)? else {
                                return None;
                            };
                            if is_helper {
                                if n != 0 {
                                    return None;
                                }
                            } else if query.is_none() && n != 0 {
                                query = Some(name);
                            }
                        }
                    }
                }
            }
        }

        let set = set?;
        let query = query?;
        let mark = builder.checkpoint();
        let kind = match query {
            "TYPE" => VarInfoKind::Type,
            "DIMNUM" => VarInfoKind::DimNum,
            name if name.starts_with("DIMSIZE") => {
                let k = match name.strip_prefix("DIMSIZE") {
                    None | Some("") => 1usize,
                    Some(digits) => digits.parse::<usize>().ok()?,
                };
                let dim = u8::try_from(k.checked_sub(1)?).ok()?;
                VarInfoKind::DimSize(dim)
            }
            "LENGTH" if set.space == VarSpace::Dollar => VarInfoKind::Length,
            "STRTYPE" if set.space == VarSpace::Dollar => VarInfoKind::StrType,
            "SEARCH" => {
                let start = match no_win {
                    None => None,
                    Some(w) => match self.compile_expr_payload(script.window_payload(w), builder) {
                        Some(expr) => Some(expr),
                        None => {
                            builder.rollback(mark);
                            return None;
                        }
                    },
                };
                if set.space == VarSpace::At {
                    let w = int_win?;
                    let needle = match self.compile_expr_payload(script.window_payload(w), builder)
                    {
                        Some(expr) => expr,
                        None => {
                            builder.rollback(mark);
                            return None;
                        }
                    };
                    VarInfoKind::SearchInt { needle, start }
                } else if set.space == VarSpace::Dollar {
                    let w = str_win?;
                    let instrs = match self.decode_window_strict(script.window_payload(w)) {
                        Some(list) => list,
                        None => {
                            builder.rollback(mark);
                            return None;
                        }
                    };
                    if let Some(bytes) = self.decode_str_literal(&instrs) {
                        let Some(span) = builder.add_str(&bytes) else {
                            builder.rollback(mark);
                            return None;
                        };
                        VarInfoKind::SearchStrLit { span, start }
                    } else if let Some((parts_start, parts_len)) =
                        self.compile_str_expr_checked(&instrs, builder)
                    {
                        VarInfoKind::SearchStrParts {
                            parts_start,
                            parts_len,
                            start,
                        }
                    } else {
                        builder.rollback(mark);
                        return None;
                    }
                } else {
                    builder.rollback(mark);
                    return None;
                }
            }
            _ => {
                builder.rollback(mark);
                return None;
            }
        };

        let idx = u32::try_from(builder.varinfos.len()).ok()?;
        builder.varinfos.push(VarInfoPlan { set, target, kind });
        Some(Plan::VarInfo(idx))
    }
}
