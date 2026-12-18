use super::*;
impl Vm {
    pub(crate) fn compile_str_expr_checked(
        &self,
        instrs: &[RawInstr],
        builder: &mut ScriptBuilder,
    ) -> Option<(u32, u8)> {
        let mark = builder.checkpoint();
        let out = self.compile_str_expr(instrs, builder);
        if out.is_none() {
            builder.rollback(mark);
        }
        out
    }

    pub(crate) fn compile_str_expr(
        &self,
        instrs: &[RawInstr],
        builder: &mut ScriptBuilder,
    ) -> Option<(u32, u8)> {
        if instrs.is_empty() {
            return None;
        }
        let mark = builder.checkpoint();
        let mut stack: SmallVec<[StrTerm; 16]> = SmallVec::new();

        for (i, ins) in instrs.iter().enumerate() {
            match ins.op {
                0x4d => {
                    let Some(decoded) =
                        crate::expr::decode_string_literal_with(&ins.payload, self.script_codec)
                            .ok()
                    else {
                        builder.rollback(mark);
                        return None;
                    };
                    let Some(span) = builder.add_str(&decoded) else {
                        builder.rollback(mark);
                        return None;
                    };
                    stack.push(StrTerm::Parts(smallvec![StrPart::Lit(span)]));
                }
                0x48 => {
                    let Some(var) = var_of_instr(ins) else {
                        builder.rollback(mark);
                        return None;
                    };
                    if var.id >= self.sys_count && var.space == VarSpace::Dollar {
                        stack.push(StrTerm::Parts(smallvec![StrPart::Var(var)]));
                    } else if var.space == VarSpace::At {
                        stack.push(StrTerm::IntSpan(i, i + 1));
                    } else {
                        builder.rollback(mark);
                        return None;
                    }
                }
                0x56 | 0x76 => {
                    let Some(var) = var_of_instr(ins) else {
                        builder.rollback(mark);
                        return None;
                    };
                    stack.push(StrTerm::Ref(var, i));
                }
                0x2c => {}
                0x29 => {
                    let Some(at) = stack.iter().rposition(|t| matches!(t, StrTerm::Ref(_, _)))
                    else {
                        builder.rollback(mark);
                        return None;
                    };
                    let StrTerm::Ref(var, ref_i) = stack[at] else {
                        builder.rollback(mark);
                        return None;
                    };
                    if !stack[at + 1..]
                        .iter()
                        .all(|t| matches!(t, StrTerm::IntSpan(_, _)))
                    {
                        builder.rollback(mark);
                        return None;
                    }
                    let dims = stack.len() - at - 1;
                    if dims == 0 || dims > 4 {
                        builder.rollback(mark);
                        return None;
                    }
                    if var.space == VarSpace::Dollar {
                        if dims != 1 {
                            builder.rollback(mark);
                            return None;
                        }
                        let Some(idx_expr) =
                            self.compile_expr_instrs(&instrs[ref_i + 1..i], builder)
                        else {
                            builder.rollback(mark);
                            return None;
                        };
                        let part = if var.id < self.sys_count {
                            match self.str_sys_kind(var.id) {
                                Some(0) => StrPart::Pstr(idx_expr),
                                Some(1) => StrPart::Rstr(idx_expr),
                                Some(2) => StrPart::Tstr(idx_expr),
                                _ => {
                                    builder.rollback(mark);
                                    return None;
                                }
                            }
                        } else {
                            StrPart::Arr1(var, idx_expr)
                        };
                        stack.truncate(at);
                        stack.push(StrTerm::Parts(smallvec![part]));
                    } else if var.space == VarSpace::At {
                        stack.truncate(at);
                        stack.push(StrTerm::IntSpan(ref_i, i + 1));
                    } else {
                        builder.rollback(mark);
                        return None;
                    }
                }
                0x73 => {
                    let Some(StrTerm::IntSpan(s, e)) = stack.pop() else {
                        builder.rollback(mark);
                        return None;
                    };
                    let Some(int_expr) = self.compile_expr_instrs(&instrs[s..e], builder) else {
                        builder.rollback(mark);
                        return None;
                    };
                    stack.push(StrTerm::Parts(smallvec![StrPart::Int(int_expr)]));
                }
                0x2b => {
                    let (Some(rhs), Some(lhs)) = (stack.pop(), stack.pop()) else {
                        builder.rollback(mark);
                        return None;
                    };
                    match (lhs, rhs) {
                        (StrTerm::Parts(mut a), StrTerm::Parts(b)) => {
                            a.extend(b);
                            stack.push(StrTerm::Parts(a));
                        }
                        (StrTerm::IntSpan(s, _), StrTerm::IntSpan(_, _)) => {
                            stack.push(StrTerm::IntSpan(s, i + 1));
                        }
                        _ => {
                            builder.rollback(mark);
                            return None;
                        }
                    }
                }
                0x42 | 0x57 | 0x49 | 0x4c => {
                    stack.push(StrTerm::IntSpan(i, i + 1));
                }
                0x21 | 0x25 | 0x26 | 0x2a | 0x2d | 0x2f | 0x3c | 0x3d | 0x3e | 0x41 | 0x4f
                | 0x53 | 0x5a | 0x5e | 0x7c => {
                    let Some(StrTerm::IntSpan(_, _)) = stack.pop() else {
                        builder.rollback(mark);
                        return None;
                    };
                    let Some(StrTerm::IntSpan(s, _)) = stack.pop() else {
                        builder.rollback(mark);
                        return None;
                    };
                    stack.push(StrTerm::IntSpan(s, i + 1));
                }
                0x52 | 0x69 => {
                    let Some(StrTerm::IntSpan(s, _)) = stack.pop() else {
                        builder.rollback(mark);
                        return None;
                    };
                    stack.push(StrTerm::IntSpan(s, i + 1));
                }
                _ => {
                    builder.rollback(mark);
                    return None;
                }
            }
        }

        if stack.len() != 1 {
            builder.rollback(mark);
            return None;
        }
        let Some(StrTerm::Parts(parts)) = stack.pop() else {
            builder.rollback(mark);
            return None;
        };
        let Some(start) = u32::try_from(builder.str_parts.len()).ok() else {
            builder.rollback(mark);
            return None;
        };
        let Some(len) = u8::try_from(parts.len()).ok().filter(|&n| n > 0) else {
            builder.rollback(mark);
            return None;
        };
        builder.str_parts.extend(parts);
        Some((start, len))
    }

    pub(crate) fn compile_rpn_into(
        &self,
        instrs: &[RawInstr],
        builder: &mut ScriptBuilder,
        allow_multi: bool,
    ) -> Option<usize> {
        if instrs.is_empty() {
            return None;
        }
        let mut sym: SmallVec<[SymVal; 16]> = SmallVec::new();
        let mut rt_depth = 0usize;
        let mut max_rt_depth = 0usize;

        for ins in instrs {
            match ins.op {
                0x42 if ins.payload.len() == 1 => {
                    let op = builder.add_int(i64::from(ins.payload[0] as i8))?;
                    builder.exprs.push(op);
                    sym.push(SymVal::Int);
                    rt_depth += 1;
                }
                0x57 if ins.payload.len() == 2 => {
                    let op = builder.add_int(i64::from(i16::from_le_bytes([
                        ins.payload[0],
                        ins.payload[1],
                    ])))?;
                    builder.exprs.push(op);
                    sym.push(SymVal::Int);
                    rt_depth += 1;
                }
                0x49 if ins.payload.len() == 4 => {
                    let op = builder.add_int(i64::from(i32::from_le_bytes([
                        ins.payload[0],
                        ins.payload[1],
                        ins.payload[2],
                        ins.payload[3],
                    ])))?;
                    builder.exprs.push(op);
                    sym.push(SymVal::Int);
                    rt_depth += 1;
                }
                0x4c if ins.payload.len() == 8 => {
                    let op = builder.add_int(i64::from_le_bytes([
                        ins.payload[0],
                        ins.payload[1],
                        ins.payload[2],
                        ins.payload[3],
                        ins.payload[4],
                        ins.payload[5],
                        ins.payload[6],
                        ins.payload[7],
                    ]))?;
                    builder.exprs.push(op);
                    sym.push(SymVal::Int);
                    rt_depth += 1;
                }
                0x4d => {
                    let decoded =
                        crate::expr::decode_string_literal_with(&ins.payload, self.script_codec)
                            .ok()?;
                    let span = builder.add_str(&decoded)?;
                    sym.push(SymVal::StrLit(span));
                }
                0x48 => {
                    let var = var_of_instr(ins)?;
                    if var.id < self.sys_count {
                        if var.space != VarSpace::At {
                            return None;
                        }
                        let op = self.sys_scalar_op(var.id)?;
                        builder.exprs.push(op);
                        sym.push(SymVal::Int);
                        rt_depth += 1;
                    } else if var.space == VarSpace::At {
                        builder.exprs.push(ExprOp::LoadVar(var));
                        sym.push(SymVal::Int);
                        rt_depth += 1;
                    } else if var.space == VarSpace::Dollar {
                        sym.push(SymVal::StrVar(var.id));
                    } else {
                        return None;
                    }
                }
                0x56 | 0x76 => {
                    let var = var_of_instr(ins)?;
                    if !matches!(var.space, VarSpace::At | VarSpace::Dollar) {
                        return None;
                    }
                    sym.push(SymVal::Ref(var));
                }
                0x2c => {}
                0x29 => {
                    let at = sym.iter().rposition(|v| matches!(v, SymVal::Ref(_)))?;
                    let var = match sym[at] {
                        SymVal::Ref(v) => v,
                        _ => return None,
                    };
                    let dims = sym.len() - at - 1;
                    if dims == 0 || dims > 4 {
                        return None;
                    }
                    for s in &sym[at + 1..] {
                        if !matches!(s, SymVal::Int) {
                            return None;
                        }
                    }
                    sym.truncate(at);
                    if rt_depth < dims {
                        return None;
                    }
                    if var.id < self.sys_count {
                        if var.space == VarSpace::At {
                            let op = self.sys_array_op(var.id, dims as u8)?;
                            builder.exprs.push(op);
                            rt_depth = rt_depth - dims + 1;
                            sym.push(SymVal::Int);
                        } else if var.space == VarSpace::Dollar && dims == 1 {
                            let which = self.str_sys_kind(var.id)?;
                            sym.push(SymVal::StrSys(which));
                        } else {
                            return None;
                        }
                    } else if var.space == VarSpace::At {
                        let op = match dims {
                            1 => ExprOp::LoadArr1(var),
                            2 => ExprOp::LoadArr2(var),
                            _ => ExprOp::LoadArrN {
                                var,
                                dims: dims as u8,
                            },
                        };
                        builder.exprs.push(op);
                        rt_depth = rt_depth - dims + 1;
                        sym.push(SymVal::Int);
                    } else if var.space == VarSpace::Dollar && dims == 1 {
                        sym.push(SymVal::StrArr1(var.id));
                    } else {
                        return None;
                    }
                }
                0x3d | 0x21 => {
                    let ne = ins.op == 0x21;
                    let rhs = sym.pop()?;
                    let lhs = sym.pop()?;
                    match (lhs, rhs) {
                        (SymVal::Int, SymVal::Int) => {
                            if rt_depth < 2 {
                                return None;
                            }
                            builder.exprs.push(ExprOp::Bin(ins.op));
                            rt_depth -= 1;
                        }
                        (SymVal::StrVar(var), SymVal::StrLit(span))
                        | (SymVal::StrLit(span), SymVal::StrVar(var)) => {
                            builder.exprs.push(ExprOp::StrVarEqLit { var, span, ne });
                            rt_depth += 1;
                        }
                        (SymVal::StrVar(lhs), SymVal::StrVar(rhs)) => {
                            builder.exprs.push(ExprOp::StrVarEqVar { lhs, rhs, ne });
                            rt_depth += 1;
                        }
                        (SymVal::StrArr1(var), SymVal::StrLit(span))
                        | (SymVal::StrLit(span), SymVal::StrArr1(var)) => {
                            if rt_depth < 1 {
                                return None;
                            }
                            builder.exprs.push(ExprOp::StrArr1EqLit { var, span, ne });
                        }
                        (SymVal::StrArr1(arr), SymVal::StrVar(var))
                        | (SymVal::StrVar(var), SymVal::StrArr1(arr)) => {
                            if rt_depth < 1 {
                                return None;
                            }
                            builder.exprs.push(ExprOp::StrArr1EqVar { arr, var, ne });
                        }
                        (SymVal::StrArr1(lhs), SymVal::StrArr1(rhs)) => {
                            if rt_depth < 2 {
                                return None;
                            }
                            builder.exprs.push(ExprOp::StrArr1EqArr1 { lhs, rhs, ne });
                            rt_depth -= 1;
                        }
                        (SymVal::StrSys(which), SymVal::StrLit(span))
                        | (SymVal::StrLit(span), SymVal::StrSys(which)) => {
                            if rt_depth < 1 {
                                return None;
                            }
                            builder.exprs.push(ExprOp::StrSysEqLit { which, span, ne });
                        }
                        (SymVal::StrSys(which), SymVal::StrVar(var))
                        | (SymVal::StrVar(var), SymVal::StrSys(which)) => {
                            if rt_depth < 1 {
                                return None;
                            }
                            builder.exprs.push(ExprOp::StrSysEqVar { which, var, ne });
                        }
                        _ => return None,
                    }
                    sym.push(SymVal::Int);
                }
                0x25 | 0x26 | 0x2a | 0x2b | 0x2d | 0x2f | 0x3c | 0x3e | 0x41 | 0x4f | 0x53
                | 0x5a | 0x5e | 0x7c => {
                    let rhs = sym.pop()?;
                    let lhs = sym.pop()?;
                    if !matches!((lhs, rhs), (SymVal::Int, SymVal::Int)) || rt_depth < 2 {
                        return None;
                    }
                    builder.exprs.push(ExprOp::Bin(ins.op));
                    rt_depth -= 1;
                    sym.push(SymVal::Int);
                }
                0x52 => {
                    let v = sym.pop()?;
                    if !matches!(v, SymVal::Int) || rt_depth < 1 {
                        return None;
                    }
                    builder.exprs.push(ExprOp::Neg);
                    sym.push(SymVal::Int);
                }
                0x69 => {
                    if !matches!(sym.last(), Some(SymVal::Int)) || rt_depth < 1 {
                        return None;
                    }
                }
                _ => return None,
            }
            if rt_depth > max_rt_depth {
                max_rt_depth = rt_depth;
            }
            if max_rt_depth > EVAL_STACK_CAP {
                return None;
            }
        }

        if !sym.iter().all(|v| matches!(v, SymVal::Int)) {
            return None;
        }
        if rt_depth != sym.len() {
            return None;
        }
        if allow_multi {
            if rt_depth == 0 || rt_depth > 4 {
                return None;
            }
            Some(rt_depth)
        } else if rt_depth == 1 {
            Some(1)
        } else {
            None
        }
    }

    pub(crate) fn compile_expr_instrs(
        &self,
        instrs: &[RawInstr],
        builder: &mut ScriptBuilder,
    ) -> Option<ExprRef> {
        let mark = builder.checkpoint();
        let start = builder.exprs.len();
        if self.compile_rpn_into(instrs, builder, false).is_none() {
            builder.rollback(mark);
            return None;
        }
        let len = builder.exprs.len() - start;
        if len == 1 {
            match builder.exprs[start] {
                ExprOp::ConstI32(value) => {
                    builder.exprs.pop();
                    return Some(ExprRef::Const(value));
                }
                ExprOp::LoadVar(var) => {
                    builder.exprs.pop();
                    return Some(ExprRef::Var(var));
                }
                _ => {}
            }
        }
        let start_u32 = u32::try_from(start).ok();
        let len_u16 = u16::try_from(len).ok();
        match (start_u32, len_u16) {
            (Some(start), Some(len)) => Some(ExprRef::Code { start, len }),
            _ => {
                builder.rollback(mark);
                None
            }
        }
    }

    pub(crate) fn compile_expr_payload(
        &self,
        payload: Option<&[u8]>,
        builder: &mut ScriptBuilder,
    ) -> Option<ExprRef> {
        let instrs = self.decode_window_strict(payload)?;
        self.compile_expr_instrs(&instrs, builder)
    }
}
