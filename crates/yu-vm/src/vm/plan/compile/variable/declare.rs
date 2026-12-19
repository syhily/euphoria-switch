use crate::Value;
use crate::semantics::RefIntParamMode;
use crate::tables::ScriptFile;
use crate::tables::WindowRec;
use crate::value::ElemType;
use crate::value::VarSpace;
use crate::vm::Vm;
use crate::vm::plan::ExprRef;
use crate::vm::plan::Plan;
use crate::vm::plan::ScriptBuilder;

impl Vm {
    pub(crate) fn compile_declare(
        &self,
        opcode: u8,
        windows: &[WindowRec],
        script: &ScriptFile,
        builder: &mut ScriptBuilder,
    ) -> Option<Plan> {
        let ty = match self.tables.boot.yscm.command(opcode).map(|decl| decl.name.as_str()) {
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
}
