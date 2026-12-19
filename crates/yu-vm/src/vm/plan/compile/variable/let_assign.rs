use crate::value::VarSpace;
use crate::vm::Vm;
use crate::vm::plan::EVAL_STACK_CAP;
use crate::vm::plan::Plan;
use crate::vm::plan::ScriptBuilder;
use crate::vm::plan::run::var_of_instr;

impl Vm {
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
}
