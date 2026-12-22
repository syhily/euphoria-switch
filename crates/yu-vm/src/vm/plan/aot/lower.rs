use yu_model::value::VarRef;
use yu_model::value::VarSpace;

use crate::vm::plan::ExprOp;
use crate::vm::plan::ExprOp::Bin;
use crate::vm::plan::ExprOp::ConstI32;
use crate::vm::plan::ExprOp::ConstPool;
use crate::vm::plan::ExprOp::LoadArr1;
use crate::vm::plan::ExprOp::LoadArr2;
use crate::vm::plan::ExprOp::LoadArrN;
use crate::vm::plan::ExprOp::LoadCountCode;
use crate::vm::plan::ExprOp::LoadInp;
use crate::vm::plan::ExprOp::LoadKeyCode;
use crate::vm::plan::ExprOp::LoadLc;
use crate::vm::plan::ExprOp::LoadMouseX;
use crate::vm::plan::ExprOp::LoadMouseY;
use crate::vm::plan::ExprOp::LoadPflg;
use crate::vm::plan::ExprOp::LoadPint;
use crate::vm::plan::ExprOp::LoadRflg;
use crate::vm::plan::ExprOp::LoadRint;
use crate::vm::plan::ExprOp::LoadSys;
use crate::vm::plan::ExprOp::LoadSysArr;
use crate::vm::plan::ExprOp::LoadTint;
use crate::vm::plan::ExprOp::LoadVar;
use crate::vm::plan::ExprOp::Neg;
use crate::vm::plan::ExprOp::StrArr1EqArr1;
use crate::vm::plan::ExprOp::StrArr1EqLit;
use crate::vm::plan::ExprOp::StrArr1EqVar;
use crate::vm::plan::ExprOp::StrArr2EqLit;
use crate::vm::plan::ExprOp::StrArr2EqVar;
use crate::vm::plan::ExprOp::StrSysEqLit;
use crate::vm::plan::ExprOp::StrSysEqVar;
use crate::vm::plan::ExprOp::StrVarEqLit;
use crate::vm::plan::ExprOp::StrVarEqVar;
use crate::vm::plan::ExprRef;
use crate::vm::plan::Op;
use crate::vm::plan::Plan;
use crate::vm::plan::aot::Reg;
use crate::vm::plan::aot::Sink;
use crate::vm::plan::aot::Statement;
use crate::vm::plan::int_binary;

pub fn lower(op: Op, exprs: &[ExprOp]) -> Option<Statement> {
    let control = match op.plan {
        Plan::IfEnd => Some(Sink::EndIf),
        Plan::IfBlend => Some(Sink::Blend),
        Plan::LoopEnd => Some(Sink::EndLoop),
        Plan::Gosub(i) => Some(Sink::Call(i)),
        Plan::Return { rets_start, rets_len } => Some(Sink::Return(rets_start, rets_len)),
        _ => None,
    };
    if let Some(sink) = control {
        return Some(Statement {
            opcode: op.opcode,
            regs: Vec::new(),
            result: 0,
            sink,
        });
    }
    if let Plan::Cg {
        id_start,
        id_len,
        idno_start,
        idno_len,
        args_start,
        args_len,
        file_slot,
    } = op.plan
    {
        return Some(Statement {
            opcode: op.opcode,
            regs: Vec::new(),
            result: 0,
            sink: Sink::Cg {
                id_start,
                id_len,
                idno_start,
                idno_len,
                args_start,
                args_len,
                file_slot,
            },
        });
    }
    if let Plan::CgAct(index) = op.plan {
        return Some(Statement {
            opcode: op.opcode,
            regs: Vec::new(),
            result: 0,
            sink: Sink::CgAct(index),
        });
    }
    if let Plan::VarInfo(index) = op.plan {
        return Some(Statement {
            opcode: op.opcode,
            regs: Vec::new(),
            result: 0,
            sink: Sink::VarInfo(index),
        });
    }
    let simple = match op.plan {
        Plan::Noop => Some(Sink::Noop),
        Plan::ElseAlways => Some(Sink::ElseAlways),
        Plan::LoopInf { end_pc } => {
            return Some(Statement {
                opcode: op.opcode,
                regs: vec![Reg::Imm(-1)],
                result: 0,
                sink: Sink::Loop(end_pc),
            });
        }
        Plan::LetStrLit { var, span } if var.space == VarSpace::Dollar => Some(Sink::StrLit {
            var: var.id,
            span,
            declare: false,
        }),
        Plan::DeclareStrLit { var, span } if var.space == VarSpace::Dollar => Some(Sink::StrLit {
            var: var.id,
            span,
            declare: true,
        }),
        Plan::LetStrVar { dst, src } if dst.space == VarSpace::Dollar && src.space == VarSpace::Dollar => {
            Some(Sink::StrVar {
                dst: dst.id,
                src: src.id,
                declare: false,
            })
        }
        Plan::DeclareStrVar { dst, src } if dst.space == VarSpace::Dollar && src.space == VarSpace::Dollar => {
            Some(Sink::StrVar {
                dst: dst.id,
                src: src.id,
                declare: true,
            })
        }
        Plan::DeclareFloat { var, pool_idx } if var.space == VarSpace::At => Some(Sink::DeclareFloat(var.id, pool_idx)),
        _ => None,
    };
    if let Some(sink) = simple {
        return Some(Statement {
            opcode: op.opcode,
            regs: Vec::new(),
            result: 0,
            sink,
        });
    }
    let string = match op.plan {
        Plan::LetStrParts { var, start, len } if var.space == VarSpace::Dollar => Some((var.id, start, len, false)),
        Plan::DeclareStrParts { var, start, len } if var.space == VarSpace::Dollar => Some((var.id, start, len, true)),
        _ => None,
    };
    if let Some((var, start, len, declare)) = string {
        return Some(Statement {
            opcode: op.opcode,
            regs: Vec::new(),
            result: 0,
            sink: Sink::StrParts {
                var,
                start,
                len,
                declare,
            },
        });
    }
    let mut single = [ExprOp::LoadLc];
    let (code, mut sink, dims) = match op.plan {
        Plan::LetArray {
            var,
            op,
            dims,
            code_start,
            code_len,
        } if var.space == VarSpace::At => {
            let start = code_start as usize;
            (
                exprs.get(start..start + code_len as usize)?,
                Sink::Array(var.id, op, vec![]),
                dims as usize,
            )
        }
        Plan::LetStrArray {
            var,
            dims,
            code_start,
            code_len,
            parts_start,
            parts_len,
        } if var.space == VarSpace::Dollar => {
            let start = code_start as usize;
            (
                exprs.get(start..start + code_len as usize)?,
                Sink::StrArray {
                    var: var.id,
                    parts_start,
                    parts_len,
                    indices: Vec::new(),
                },
                dims as usize,
            )
        }
        plan => {
            let (expr, sink) = match plan {
                Plan::Shift { var, pos, push } => (
                    ExprRef::Var(VarRef::new(VarSpace::At, pos)),
                    Sink::Shift(var.id, var.space == VarSpace::Dollar, push),
                ),
                Plan::DeclareInt { var, init } if var.space == VarSpace::At => (init, Sink::Declare(var.id)),
                Plan::LetScalar { var, op, value } if var.space == VarSpace::At => (value, Sink::Assign(var.id, op)),
                Plan::If {
                    cond,
                    else_pc,
                    end_pc,
                    fused_end_opcode,
                } if end_pc != 0 => (cond, Sink::Branch(else_pc, end_pc, fused_end_opcode)),
                Plan::ElseCond { cond, next_pc } => (cond, Sink::Else(next_pc)),
                Plan::Loop { limit, end_pc } => (limit, Sink::Loop(end_pc)),
                _ => return None,
            };
            let code = match expr {
                ExprRef::Const(n) => {
                    single[0] = ExprOp::ConstI32(n);
                    &single[..]
                }
                ExprRef::Var(v) => {
                    single[0] = ExprOp::LoadVar(v);
                    &single[..]
                }
                ExprRef::Code { start, len } => exprs.get(start as usize..start as usize + len as usize)?,
                ExprRef::Direct(_) => return None,
            };
            (code, sink, 0)
        }
    };
    if code.len() > 32 {
        return None;
    }
    let mut regs = Vec::new();
    let mut stack = Vec::new();
    for &ins in code {
        let reg = match ins {
            ConstI32(n) => Reg::Imm(i64::from(n)),
            LoadVar(v) if v.space == VarSpace::At => Reg::Load(v.id),
            LoadArr1(v) if v.space == VarSpace::At => Reg::Index(v.id, stack.pop()?),
            LoadArr2(v) if v.space == VarSpace::At => {
                let j = stack.pop()?;
                Reg::Cell(v.id, stack.pop()?, j)
            }
            LoadLc => Reg::Counter,
            StrSysEqLit { which, span, ne } => Reg::StrArgEq(which, stack.pop()?, span, ne),
            StrArr1EqVar { arr, var, ne } => Reg::StrArrEq(arr, stack.pop()?, var, ne),
            StrArr1EqLit { var, span, ne } => Reg::StrArrLit(var, stack.pop()?, span, ne),
            StrArr2EqLit { var, span, ne } => {
                let b = stack.pop()?;
                let a = stack.pop()?;
                Reg::StrArr2Lit(var, a, b, span, ne)
            }
            StrArr2EqVar { arr, var, ne } => {
                let b = stack.pop()?;
                let a = stack.pop()?;
                Reg::StrArr2Var(arr, a, b, var, ne)
            }
            StrVarEqLit { var, span, ne } => Reg::StrVarLit(var, span, ne),
            StrVarEqVar { lhs, rhs, ne } => Reg::StrVarEqVar(lhs, rhs, ne),
            StrArr1EqArr1 { lhs, rhs, ne } => {
                let ridx = stack.pop()?;
                Reg::StrArrArr(lhs, stack.pop()?, rhs, ridx, ne)
            }
            StrSysEqVar { which, var, ne } => Reg::StrSysVar(which, stack.pop()?, var, ne),
            ConstPool(idx) => Reg::ConstPool(idx),
            LoadMouseX => Reg::MouseX,
            LoadMouseY => Reg::MouseY,
            LoadCountCode(code) => Reg::CountCode(code),
            LoadArrN { var, dims } if var.space == VarSpace::At => {
                let d = usize::from(dims);
                if stack.len() < d {
                    return None;
                }
                let indices = stack.split_off(stack.len() - d);
                Reg::NdIndex(var.id, indices)
            }
            LoadSysArr { id, dims } => {
                let d = usize::from(dims);
                if stack.len() < d {
                    return None;
                }
                let indices = stack.split_off(stack.len() - d);
                Reg::SysArr(id, indices)
            }
            LoadPflg | LoadRflg | LoadTint => {
                let Reg::Imm(n @ 1..=16) = regs[stack.pop()?] else {
                    return None;
                };
                match ins {
                    LoadPflg => Reg::ArgFlag(n as usize - 1),
                    LoadRflg => Reg::RetFlag(n as usize - 1),
                    _ => Reg::TaskInt(n as usize - 1),
                }
            }
            LoadInp => Reg::Input(stack.pop()?),
            LoadKeyCode(code) => Reg::KeyCode(code),
            LoadSys(id) => Reg::SysInt(id),
            LoadPint | LoadRint => {
                let Reg::Imm(n @ 1..=16) = regs[stack.pop()?] else {
                    return None;
                };
                Reg::Param(matches!(ins, LoadRint), n as usize - 1)
            }
            Bin(op) => {
                let rhs = stack.pop()?;
                let lhs = stack.pop()?;
                match (&regs[lhs], &regs[rhs]) {
                    (Reg::Imm(a), Reg::Imm(b)) => Reg::Imm(int_binary(op, *a, *b)),
                    _ => Reg::Binary(op, lhs, rhs),
                }
            }
            Neg => {
                let value = stack.pop()?;
                match &regs[value] {
                    Reg::Imm(n) => Reg::Imm(n.wrapping_neg()),
                    _ => Reg::Negate(value),
                }
            }
            _ => return None,
        };
        let index = regs.iter().position(|r| *r == reg).unwrap_or_else(|| {
            regs.push(reg);
            regs.len() - 1
        });
        stack.push(index);
    }
    if matches!(sink, Sink::StrArray { .. }) {
        if stack.len() != dims || stack.is_empty() {
            return None;
        }
        if let Sink::StrArray { indices, .. } = &mut sink {
            *indices = stack;
        }
        return Some(Statement {
            opcode: op.opcode,
            regs,
            result: 0,
            sink,
        });
    }
    let result = stack.pop()?;
    if stack.len() != dims {
        return None;
    }
    if let Sink::Array(_, _, indices) = &mut sink {
        *indices = stack;
    }
    Some(Statement {
        opcode: op.opcode,
        regs,
        result,
        sink,
    })
}
