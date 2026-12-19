use yu_model::expr::RawInstr;
use yu_model::expr::SimpleExpr;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;

use crate::semantics::WindowPayloadMode;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::plan::ExprRef;
use crate::vm::plan::IntExpr;
use crate::vm::plan::ScriptBuilder;
use crate::vm::plan::expr::ExprOp;

impl Vm {
    pub(crate) fn plain_var(&self, var: VarRef) -> bool {
        matches!(var.space, VarSpace::At | VarSpace::Dollar) && var.id >= self.sys_count
    }

    pub(crate) fn int_expr_of(&self, simple: SimpleExpr) -> Option<IntExpr> {
        let plain = |var: VarRef| self.plain_var(var);
        Some(match simple {
            SimpleExpr::Const(value) => IntExpr::Const(value),
            SimpleExpr::Var(var) if plain(var) => IntExpr::Var(var),
            SimpleExpr::VarOpConst { var, op, value } if plain(var) => IntExpr::VarOpConst { var, op, value },
            SimpleExpr::ConstOpVar { value, op, var } if plain(var) => IntExpr::ConstOpVar { value, op, var },
            SimpleExpr::VarOpVar { lhs, op, rhs } if plain(lhs) && plain(rhs) => IntExpr::VarOpVar { lhs, op, rhs },
            _ => return None,
        })
    }

    pub(crate) fn window_int_expr(&self, simple: Option<SimpleExpr>) -> Option<IntExpr> {
        self.int_expr_of(simple?)
    }

    pub(crate) fn decode_window_strict(&self, payload: Option<&[u8]>) -> Option<Vec<RawInstr>> {
        let bytes = payload?;
        if (self.semantics.window_payload == WindowPayloadMode::RecordDelimited || self.data_loose)
            && bytes.first() == Some(&0x4d)
            && yu_model::expr::window_literal_unclosed(bytes, self.script_codec)
        {
            return None;
        }
        yu_model::expr::decode(bytes).ok()
    }

    pub(crate) fn decode_str_literal(&self, instrs: &[RawInstr]) -> Option<Vec<u8>> {
        let [ins] = instrs else { return None };
        if ins.op != 0x4d {
            return None;
        }
        yu_model::expr::decode_string_literal_with(&ins.payload, self.script_codec).ok()
    }

    pub(crate) fn str_sys_kind(&self, id: u16) -> Option<u8> {
        match self.tables.boot.sysvars.get(id)?.name.as_str() {
            "_PSTR" => Some(0),
            "_RSTR" => Some(1),
            "_TSTR" => Some(2),
            _ => None,
        }
    }

    pub(crate) fn materialize_expr(&self, expr: ExprRef, builder: &mut ScriptBuilder) -> Option<(u32, u16)> {
        let start = u32::try_from(builder.exprs.len()).ok()?;
        match expr {
            ExprRef::Const(v) => {
                let op = builder.add_int(i64::from(v))?;
                builder.exprs.push(op);
            }
            ExprRef::Var(var) => builder.exprs.push(ExprOp::LoadVar(var)),
            ExprRef::Code { start, len } => return Some((start, len)),
            ExprRef::Direct(_) => return None,
        }
        let len = u16::try_from(builder.exprs.len() - start as usize).ok()?;
        Some((start, len))
    }

    pub(crate) fn sys_scalar_op(&self, id: u16) -> Option<ExprOp> {
        let name = self.tables.boot.sysvars.get(id)?.name.as_str();
        Some(match name {
            "_LC" => ExprOp::LoadLc,
            "_MOUSE_X" | "_MOUSE_X0" => ExprOp::LoadMouseX,
            "_MOUSE_Y" | "_MOUSE_Y0" => ExprOp::LoadMouseY,
            _ => {
                if let Some(code) = self.binding.key_code_of_id(id) {
                    ExprOp::LoadKeyCode(code)
                } else if let Some(code) = self.binding.count_code_of_id(id) {
                    ExprOp::LoadCountCode(code)
                } else {
                    ExprOp::LoadSys(id)
                }
            }
        })
    }

    pub(crate) fn sys_array_op(&self, id: u16, dims: u8) -> Option<ExprOp> {
        let name = self.tables.boot.sysvars.get(id)?.name.as_str();
        if dims == 1 {
            match name {
                "_PINT" => return Some(ExprOp::LoadPint),
                "_RINT" => return Some(ExprOp::LoadRint),
                "_PFLG" => return Some(ExprOp::LoadPflg),
                "_RFLG" => return Some(ExprOp::LoadRflg),
                "_TINT" => return Some(ExprOp::LoadTint),
                "_INP" => return Some(ExprOp::LoadInp),
                _ => {}
            }
        }
        Some(ExprOp::LoadSysArr { id, dims })
    }

    #[inline]
    pub(crate) fn str_sys_slice<'a>(&self, st: &'a ExecState, which: u8, n: i64) -> Option<&'a [u8]> {
        if !(1..=16).contains(&n) {
            return None;
        }
        let idx = (n - 1) as usize;
        match which {
            0 => {
                if self.extensions.is_some() {
                    return None;
                }
                let frame = st.frames.last()?;
                match &frame.args[idx] {
                    None => Some(&[]),
                    Some(Value::Str(b)) => Some(b.as_slice()),
                    _ => None,
                }
            }
            1 => {
                if self.extensions.is_some() {
                    return None;
                }
                let frame = st.frames.last()?;
                match &frame.ret[idx] {
                    None => Some(&[]),
                    Some(Value::Str(b)) => Some(b.as_slice()),
                    _ => None,
                }
            }
            2 => Some(st.task_strs[idx].as_slice()),
            _ => None,
        }
    }
}
