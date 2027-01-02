use yu_model::expr::RawInstr;
use yu_model::tables::ScriptFile;
use yu_model::value::Value;
use yu_model::value::VarSpace;

use crate::vm::Vm;
use crate::vm::handlers::HandlerKind;
use crate::vm::plan::ExprRef;
use crate::vm::plan::LoopFillValue;
use crate::vm::plan::Plan;
use crate::vm::plan::compile::LoopFillPlan;
use crate::vm::plan::run::var_of_instr;
use crate::vm::plan::script::ScriptBuilder;

impl Vm {
    pub(crate) fn is_lc_instr(&self, ins: &RawInstr) -> bool {
        ins.op == 0x48
            && var_of_instr(ins).is_some_and(|v| {
                v.id < self.env.sys_count && self.tables.boot.sysvars.get(v.id).is_some_and(|d| d.name == "_LC")
            })
    }

    pub(crate) fn parse_lc_index(&self, instrs: &[RawInstr]) -> Option<i32> {
        match instrs {
            [a] if self.is_lc_instr(a) => Some(0),
            [a, b, op] if self.is_lc_instr(a) && op.op == 0x2b => {
                let Value::Int(v) = yu_model::expr::const_value_instrs(std::slice::from_ref(b))? else {
                    return None;
                };
                i32::try_from(v).ok()
            }
            [a, b, op] if self.is_lc_instr(a) && op.op == 0x2d => {
                let Value::Int(v) = yu_model::expr::const_value_instrs(std::slice::from_ref(b))? else {
                    return None;
                };
                i32::try_from(v.checked_neg()?).ok()
            }
            _ => None,
        }
    }

    fn parse_lc_affine(&self, instrs: &[RawInstr]) -> Option<(i64, i64)> {
        let (lhs, rhs, op) = match instrs {
            [a] if self.is_lc_instr(a) => return Some((1, 0)),
            [a, b, op] => (a, b, op),
            _ => return None,
        };
        let constant = |ins: &RawInstr| match yu_model::expr::const_value_instrs(std::slice::from_ref(ins)) {
            Some(Value::Int(v)) => Some(v),
            _ => None,
        };
        let (lc_first, c) = match (self.is_lc_instr(lhs), self.is_lc_instr(rhs)) {
            (true, false) => (true, constant(rhs)?),
            (false, true) => (false, constant(lhs)?),
            _ => return None,
        };
        Some(match op.op {
            0x2a => (c, 0),
            0x2b => (1, c),
            0x2d if lc_first => (1, c.wrapping_neg()),
            0x2d => (-1, c),
            _ => return None,
        })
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
        if self.plans.handler_of.get(usize::from(let_group.opcode)).copied() != Some(HandlerKind::Let)
            || self.plans.handler_of.get(usize::from(end_group.opcode)).copied() != Some(HandlerKind::Loopend)
        {
            return None;
        }
        if let Some(table) = self.script_text.translation.as_ref()
            && (table.has_literals(script_id, body_pc) || table.has_literals(script_id, end_pc))
        {
            return None;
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

        let Some(rhs_instrs) = self.decode_window_strict(script.window_payload(&let_windows[1])) else {
            builder.rollback(mark);
            return None;
        };
        if let (ExprRef::Const(count @ 1..), Some(ExprRef::Var(dst_row)), 0, [array, index, comma, column, close]) =
            (limit, row, lc_offset, rhs_instrs.as_slice())
            && matches!(array.op, 0x56 | 0x76)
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
        let value = match var.space {
            VarSpace::At => {
                let v = match rhs_instrs.as_slice() {
                    [a] => match yu_model::expr::const_value_instrs(std::slice::from_ref(a)) {
                        Some(Value::Int(v)) => Some(v),
                        _ => None,
                    },
                    [a, neg] if neg.op == 0x52 => match yu_model::expr::const_value_instrs(std::slice::from_ref(a)) {
                        Some(Value::Int(v)) => Some(v.wrapping_neg()),
                        _ => None,
                    },
                    _ => None,
                };
                match v.map(LoopFillValue::Int).or_else(|| {
                    self.parse_lc_affine(&rhs_instrs)
                        .map(|(slope, intercept)| LoopFillValue::Affine { slope, intercept })
                }) {
                    Some(value) => value,
                    None => {
                        builder.rollback(mark);
                        return None;
                    }
                }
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
}
