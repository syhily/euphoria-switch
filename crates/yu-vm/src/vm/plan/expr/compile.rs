use smallvec::SmallVec;
use smallvec::smallvec;
use yu_model::expr::RawInstr;
use yu_model::value::VarSpace;

use crate::vm::Vm;
use crate::vm::plan::ExprOp;
use crate::vm::plan::ExprRef;
use crate::vm::plan::ScriptBuilder;
use crate::vm::plan::StrTerm;
use crate::vm::plan::expr::StrPart;
use crate::vm::plan::run::var_of_instr;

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

    pub(crate) fn compile_str_expr(&self, instrs: &[RawInstr], builder: &mut ScriptBuilder) -> Option<(u32, u8)> {
        if instrs.is_empty() {
            return None;
        }
        let mark = builder.checkpoint();
        let mut stack: SmallVec<[StrTerm; 16]> = SmallVec::new();

        for (i, ins) in instrs.iter().enumerate() {
            match ins.op {
                0x4d => {
                    let Some(decoded) =
                        yu_model::expr::decode_string_literal_with(&ins.payload, self.script_codec).ok()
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
                    let Some(at) = stack.iter().rposition(|t| matches!(t, StrTerm::Ref(_, _))) else {
                        builder.rollback(mark);
                        return None;
                    };
                    let StrTerm::Ref(var, ref_i) = stack[at] else {
                        builder.rollback(mark);
                        return None;
                    };
                    if !stack[at + 1..].iter().all(|t| matches!(t, StrTerm::IntSpan(_, _))) {
                        builder.rollback(mark);
                        return None;
                    }
                    let dims = stack.len() - at - 1;
                    if dims == 0 || dims > 4 {
                        builder.rollback(mark);
                        return None;
                    }
                    if var.space == VarSpace::Dollar {
                        if dims == 2 && var.id >= self.sys_count {
                            let (Some(&StrTerm::IntSpan(s0, e0)), Some(&StrTerm::IntSpan(s1, e1))) =
                                (stack.get(at + 1), stack.get(at + 2))
                            else {
                                builder.rollback(mark);
                                return None;
                            };
                            let Some(i0_expr) = self.compile_expr_instrs(&instrs[s0..e0], builder) else {
                                builder.rollback(mark);
                                return None;
                            };
                            let Some(i1_expr) = self.compile_expr_instrs(&instrs[s1..e1], builder) else {
                                builder.rollback(mark);
                                return None;
                            };
                            stack.truncate(at);
                            stack.push(StrTerm::Parts(smallvec![StrPart::Arr2(var, i0_expr, i1_expr)]));
                            continue;
                        }
                        if dims != 1 {
                            builder.rollback(mark);
                            return None;
                        }
                        let Some(idx_expr) = self.compile_expr_instrs(&instrs[ref_i + 1..i], builder) else {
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
                0x21 | 0x25 | 0x26 | 0x2a | 0x2d | 0x2f | 0x3c | 0x3d | 0x3e | 0x41 | 0x4f | 0x53 | 0x5a | 0x5e
                | 0x7c => {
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

    pub(crate) fn compile_expr_instrs(&self, instrs: &[RawInstr], builder: &mut ScriptBuilder) -> Option<ExprRef> {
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

    pub(crate) fn compile_expr_payload(&self, payload: Option<&[u8]>, builder: &mut ScriptBuilder) -> Option<ExprRef> {
        let instrs = self.decode_window_strict(payload)?;
        self.compile_expr_instrs(&instrs, builder)
    }
}
