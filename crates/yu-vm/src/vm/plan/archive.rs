use yu_model::expr::RawInstr;
use yu_model::sysvar_abi::sha256_hex;
use yu_model::tables::ScriptFile;
use yu_model::value::VarRef;

use super::CallArg;
use super::wire::Wire;
pub use super::wire::WireError;
use crate::vm::LabelTarget;
use crate::vm::Vm;
use crate::vm::plan::CallArgExpr;
use crate::vm::plan::CallPlan;
use crate::vm::plan::CgActPlan;
use crate::vm::plan::CgArg;
use crate::vm::plan::ExprOp;
use crate::vm::plan::ExprRef;
use crate::vm::plan::LoopFillPlan;
use crate::vm::plan::LoopFillValue;
use crate::vm::plan::Op;
use crate::vm::plan::ParamTy;
use crate::vm::plan::Plan;
use crate::vm::plan::ScriptBuilder;
use crate::vm::plan::StrPart;
use crate::vm::plan::VarInfoKind;
use crate::vm::plan::VarInfoPlan;
use crate::vm::plan::wire::record;
use crate::vm::plan::wire::variants;

#[derive(Default)]
pub struct WindowPlans {
    pub spans: Vec<(u32, u32)>,
    records: Vec<u32>,
}

impl WindowPlans {
    #[cfg(yu_aot)]
    pub(super) fn len(&self) -> usize {
        self.spans.len()
    }

    pub fn push(&mut self, bytes: &[u8]) {
        let Ok(ops) = yu_model::expr::decode(bytes) else {
            self.spans.push((0, u32::MAX));
            return;
        };
        let start = u32::try_from(self.records.len()).expect("AOT record offset");
        for op in &ops {
            let len = u16::try_from(op.payload.len()).expect("YBN operand length");
            self.records.push((u32::from(len) << 8) | u32::from(op.op));
        }
        self.spans.push((start, ops.len() as u32));
    }

    pub fn materialize(&self, index: usize, bytes: &[u8]) -> Option<std::rc::Rc<[RawInstr]>> {
        let &(start, count) = self.spans.get(index)?;
        if count == u32::MAX {
            return None;
        }
        let start = start as usize;
        let records = self.records.get(start..start.checked_add(count as usize)?)?;
        let mut offset = 0usize;
        let mut ops = Vec::with_capacity(records.len());
        for &rec in records {
            let begin = offset.checked_add(3)?;
            let end = begin.checked_add((rec >> 8) as usize)?;
            ops.push(RawInstr {
                offset,
                op: rec as u8,
                payload: bytes.get(begin..end)?.to_vec(),
            });
            offset = end;
        }
        (offset == bytes.len()).then(|| ops.into())
    }
}

record!(WindowPlans { spans, records });
record!(Op { opcode, plan });
record!(LabelTarget {
    script_id,
    pc,
    base_a,
    base_b
});
record!(CallArg { idx, ty, expr });
record!(CallPlan {
    target,
    args_start,
    args_len
});
record!(CgArg { slot, comp, expr });
record!(CgActPlan {
    id_starts,
    id_lens,
    id_slots,
    idno_starts,
    idno_lens,
    idno_slots,
    args_start,
    args_len
});
record!(VarInfoPlan { set, target, kind });
record!(LoopFillPlan {
    limit,
    var,
    row,
    lc_offset,
    value,
    let_opcode,
    loopend_opcode
});
record!(ScriptBuilder {
    exprs,
    ints,
    strs,
    str_spans,
    str_parts,
    calls,
    call_args,
    cg_args,
    cgacts,
    varinfos,
    loop_fills,
    windows
});
variants!(ParamTy {0=>Int,1=>Float,2=>Str,3=>Raw});
impl Wire for ExprRef {
    fn put(&self, out: &mut Vec<u8>) -> Result<(), WireError> {
        match self {
            Self::Const(n) => {
                out.push(0);
                n.put(out)
            }
            Self::Var(v) => {
                out.push(1);
                v.put(out)
            }
            Self::Code { start, len } => {
                out.push(2);
                start.put(out)?;
                len.put(out)
            }
            Self::Direct(_) => Err(WireError),
        }
    }

    fn get(input: &mut &[u8]) -> Option<Self> {
        Some(match u8::get(input)? {
            0 => Self::Const(i32::get(input)?),
            1 => Self::Var(VarRef::get(input)?),
            2 => Self::Code {
                start: u32::get(input)?,
                len: u16::get(input)?,
            },
            _ => return None,
        })
    }
}
variants!(StrPart {0=>Lit(n),1=>Var(v),2=>Arr1(v,i),3=>Pstr(i),4=>Rstr(i),5=>Tstr(i),6=>Int(i),7=>Arr2(v,a,b)});
variants!(CallArgExpr {0=>Int(n),1=>StrLit(span),2=>StrVar(var),3=>StrParts{start,len}});
variants!(LoopFillValue {0=>Int(n),1=>Str(span)});
variants!(VarInfoKind {
    0=>Type, 1=>DimNum, 2=>DimSize(n), 3=>Length, 4=>StrType,
    5=>SearchInt{needle,start}, 6=>SearchStrLit{span,start}, 7=>SearchStrParts{parts_start,parts_len,start},
});
variants!(ExprOp {
    0=>ConstI32(n),1=>ConstPool(n),2=>LoadVar(v),3=>LoadArr1(v),4=>LoadArr2(v),5=>LoadArrN{var,dims},
    6=>LoadLc,7=>LoadMouseX,8=>LoadMouseY,9=>LoadKeyCode(n),10=>LoadCountCode(n),
    11=>LoadPint,12=>LoadRint,13=>LoadPflg,14=>LoadRflg,15=>LoadTint,16=>LoadInp,17=>LoadSys(id),
    18=>LoadSysArr{id,dims},19=>Bin(op),20=>Neg,21=>StrVarEqLit{var,span,ne},22=>StrVarEqVar{lhs,rhs,ne},
    23=>StrArr1EqLit{var,span,ne},24=>StrArr1EqVar{arr,var,ne},25=>StrArr1EqArr1{lhs,rhs,ne},
    26=>StrSysEqLit{which,span,ne},27=>StrSysEqVar{which,var,ne},
    28=>StrArr2EqLit{var,span,ne},29=>StrArr2EqVar{arr,var,ne},
});
impl Wire for Plan {
    fn put(&self, out: &mut Vec<u8>) -> Result<(), WireError> {
        match self {
            Self::Generic => {
                out.push(0);
            }
            Self::Noop => {
                out.push(1);
            }
            Self::IfEnd => {
                out.push(2);
            }
            Self::IfBlend => {
                out.push(3);
            }
            Self::LoopEnd => {
                out.push(4);
            }
            Self::ElseAlways => {
                out.push(5);
            }
            Self::If {
                cond,
                else_pc,
                end_pc,
                fused_end_opcode,
            } => {
                out.push(6);
                cond.put(out)?;
                else_pc.put(out)?;
                end_pc.put(out)?;
                fused_end_opcode.put(out)?;
            }
            Self::ElseCond { cond, next_pc } => {
                out.push(7);
                cond.put(out)?;
                next_pc.put(out)?;
            }
            Self::LoopInf { end_pc } => {
                out.push(8);
                end_pc.put(out)?;
            }
            Self::Loop { limit, end_pc } => {
                out.push(9);
                limit.put(out)?;
                end_pc.put(out)?;
            }
            Self::LoopFill(index) => {
                out.push(10);
                index.put(out)?;
            }
            Self::TransferRow {
                src,
                dst,
                src_row,
                dst_row,
                strings,
                count,
                assign,
                end,
            } => {
                out.push(11);
                src.put(out)?;
                dst.put(out)?;
                src_row.put(out)?;
                dst_row.put(out)?;
                strings.put(out)?;
                count.put(out)?;
                assign.put(out)?;
                end.put(out)?;
            }
            Self::LetScalar { var, op, value } => {
                out.push(12);
                var.put(out)?;
                op.put(out)?;
                value.put(out)?;
            }
            Self::LetArray {
                var,
                dims,
                op,
                code_len,
                code_start,
            } => {
                out.push(13);
                var.put(out)?;
                dims.put(out)?;
                op.put(out)?;
                code_len.put(out)?;
                code_start.put(out)?;
            }
            Self::LetStrLit { var, span } => {
                out.push(14);
                var.put(out)?;
                span.put(out)?;
            }
            Self::LetStrVar { dst, src } => {
                out.push(15);
                dst.put(out)?;
                src.put(out)?;
            }
            Self::LetStrParts { var, start, len } => {
                out.push(16);
                var.put(out)?;
                start.put(out)?;
                len.put(out)?;
            }
            Self::DeclareInt { var, init } => {
                out.push(17);
                var.put(out)?;
                init.put(out)?;
            }
            Self::DeclareFloat { var, pool_idx } => {
                out.push(18);
                var.put(out)?;
                pool_idx.put(out)?;
            }
            Self::DeclareStrLit { var, span } => {
                out.push(19);
                var.put(out)?;
                span.put(out)?;
            }
            Self::DeclareStrVar { dst, src } => {
                out.push(20);
                dst.put(out)?;
                src.put(out)?;
            }
            Self::DeclareStrParts { var, start, len } => {
                out.push(21);
                var.put(out)?;
                start.put(out)?;
                len.put(out)?;
            }
            Self::Cg {
                id_start,
                id_len,
                idno_start,
                idno_len,
                args_start,
                args_len,
                file_slot,
            } => {
                out.push(22);
                id_start.put(out)?;
                id_len.put(out)?;
                idno_start.put(out)?;
                idno_len.put(out)?;
                args_start.put(out)?;
                args_len.put(out)?;
                file_slot.put(out)?;
            }
            Self::Go(label) => {
                out.push(23);
                label.put(out)?;
            }
            Self::Gosub(index) => {
                out.push(24);
                index.put(out)?;
            }
            Self::Return { rets_start, rets_len } => {
                out.push(25);
                rets_start.put(out)?;
                rets_len.put(out)?;
            }
            Self::VarInfo(index) => {
                out.push(26);
                index.put(out)?;
            }
            Self::Shift { var, pos, push } => {
                out.push(27);
                var.put(out)?;
                pos.put(out)?;
                push.put(out)?;
            }
            Self::CgAct(index) => {
                out.push(28);
                index.put(out)?;
            }
            Self::LetStrArray {
                var,
                dims,
                code_start,
                code_len,
                parts_start,
                parts_len,
            } => {
                out.push(29);
                var.put(out)?;
                dims.put(out)?;
                code_start.put(out)?;
                code_len.put(out)?;
                parts_start.put(out)?;
                parts_len.put(out)?;
            }
            #[cfg(yu_aot)]
            Self::Native(_) | Self::NumberedLayers(_) | Self::RowCopy(_) => return Err(WireError),
            #[cfg(not(yu_aot))]
            Self::NumberedLayers(_) | Self::RowCopy(_) => return Err(WireError),
        }
        Ok(())
    }

    fn get(input: &mut &[u8]) -> Option<Self> {
        Some(match u8::get(input)? {
            0 => Self::Generic,
            1 => Self::Noop,
            2 => Self::IfEnd,
            3 => Self::IfBlend,
            4 => Self::LoopEnd,
            5 => Self::ElseAlways,
            6 => Self::If {
                cond: super::wire::Wire::get(input)?,
                else_pc: super::wire::Wire::get(input)?,
                end_pc: super::wire::Wire::get(input)?,
                fused_end_opcode: super::wire::Wire::get(input)?,
            },
            7 => Self::ElseCond {
                cond: super::wire::Wire::get(input)?,
                next_pc: super::wire::Wire::get(input)?,
            },
            8 => Self::LoopInf {
                end_pc: super::wire::Wire::get(input)?,
            },
            9 => Self::Loop {
                limit: super::wire::Wire::get(input)?,
                end_pc: super::wire::Wire::get(input)?,
            },
            10 => Self::LoopFill(super::wire::Wire::get(input)?),
            11 => Self::TransferRow {
                src: super::wire::Wire::get(input)?,
                dst: super::wire::Wire::get(input)?,
                src_row: super::wire::Wire::get(input)?,
                dst_row: super::wire::Wire::get(input)?,
                strings: super::wire::Wire::get(input)?,
                count: super::wire::Wire::get(input)?,
                assign: super::wire::Wire::get(input)?,
                end: super::wire::Wire::get(input)?,
            },
            12 => Self::LetScalar {
                var: super::wire::Wire::get(input)?,
                op: super::wire::Wire::get(input)?,
                value: super::wire::Wire::get(input)?,
            },
            13 => Self::LetArray {
                var: super::wire::Wire::get(input)?,
                dims: super::wire::Wire::get(input)?,
                op: super::wire::Wire::get(input)?,
                code_len: super::wire::Wire::get(input)?,
                code_start: super::wire::Wire::get(input)?,
            },
            14 => Self::LetStrLit {
                var: super::wire::Wire::get(input)?,
                span: super::wire::Wire::get(input)?,
            },
            15 => Self::LetStrVar {
                dst: super::wire::Wire::get(input)?,
                src: super::wire::Wire::get(input)?,
            },
            16 => Self::LetStrParts {
                var: super::wire::Wire::get(input)?,
                start: super::wire::Wire::get(input)?,
                len: super::wire::Wire::get(input)?,
            },
            17 => Self::DeclareInt {
                var: super::wire::Wire::get(input)?,
                init: super::wire::Wire::get(input)?,
            },
            18 => Self::DeclareFloat {
                var: super::wire::Wire::get(input)?,
                pool_idx: super::wire::Wire::get(input)?,
            },
            19 => Self::DeclareStrLit {
                var: super::wire::Wire::get(input)?,
                span: super::wire::Wire::get(input)?,
            },
            20 => Self::DeclareStrVar {
                dst: super::wire::Wire::get(input)?,
                src: super::wire::Wire::get(input)?,
            },
            21 => Self::DeclareStrParts {
                var: super::wire::Wire::get(input)?,
                start: super::wire::Wire::get(input)?,
                len: super::wire::Wire::get(input)?,
            },
            22 => Self::Cg {
                id_start: super::wire::Wire::get(input)?,
                id_len: super::wire::Wire::get(input)?,
                idno_start: super::wire::Wire::get(input)?,
                idno_len: super::wire::Wire::get(input)?,
                args_start: super::wire::Wire::get(input)?,
                args_len: super::wire::Wire::get(input)?,
                file_slot: super::wire::Wire::get(input)?,
            },
            23 => Self::Go(super::wire::Wire::get(input)?),
            24 => Self::Gosub(super::wire::Wire::get(input)?),
            25 => Self::Return {
                rets_start: super::wire::Wire::get(input)?,
                rets_len: super::wire::Wire::get(input)?,
            },
            26 => Self::VarInfo(super::wire::Wire::get(input)?),
            27 => Self::Shift {
                var: super::wire::Wire::get(input)?,
                pos: super::wire::Wire::get(input)?,
                push: super::wire::Wire::get(input)?,
            },
            28 => Self::CgAct(super::wire::Wire::get(input)?),
            29 => Self::LetStrArray {
                var: super::wire::Wire::get(input)?,
                dims: super::wire::Wire::get(input)?,
                code_start: super::wire::Wire::get(input)?,
                code_len: super::wire::Wire::get(input)?,
                parts_start: super::wire::Wire::get(input)?,
                parts_len: super::wire::Wire::get(input)?,
            },
            _ => return None,
        })
    }
}

pub(super) fn abi(vm: &Vm) -> String {
    let boot = &vm.tables.boot;
    let mut data = format!(
        "YUIR3:{:?}:{:?}:{:?}:{:?}",
        vm.script_codec, boot.yscm.version, boot.yscm.commands, boot.sysvars.decls
    )
    .into_bytes();
    for label in boot.labels.iter() {
        data.extend_from_slice(&(label.name_bytes.len() as u32).to_le_bytes());
        data.extend_from_slice(&label.name_bytes);
        data.extend_from_slice(&label.script_id.to_le_bytes());
        data.extend_from_slice(&label.pc.to_le_bytes());
        data.extend_from_slice(&label.base_a.to_le_bytes());
        data.extend_from_slice(&label.base_b.to_le_bytes());
    }
    sha256_hex(&data)
}

pub(super) fn fingerprint(script: &ScriptFile) -> String {
    let mut data = Vec::with_capacity(script.pool().len() + script.groups.len() * 4 + script.windows.len() * 12 + 16);
    data.extend_from_slice(&script.script_id.to_le_bytes());
    data.extend_from_slice(&script.version.to_le_bytes());
    data.extend_from_slice(&(script.groups.len() as u32).to_le_bytes());
    data.extend_from_slice(&(script.windows.len() as u32).to_le_bytes());
    for g in &script.groups {
        data.extend_from_slice(&g.opcode.to_le_bytes());
        data.extend_from_slice(&g.window_count.to_le_bytes());
        data.extend_from_slice(&g.param.to_le_bytes());
    }
    for w in &script.windows {
        data.extend_from_slice(&w.kind.to_le_bytes());
        data.extend_from_slice(&w.flag.to_le_bytes());
        data.extend_from_slice(&w.slot.to_le_bytes());
        data.extend_from_slice(&w.length.to_le_bytes());
        data.extend_from_slice(&w.offset.to_le_bytes());
    }
    data.extend_from_slice(script.pool());
    sha256_hex(&data)
}

pub fn encode(ops: &[Op], builder: &ScriptBuilder) -> Result<Vec<u8>, WireError> {
    let mut data = Vec::new();
    u32::try_from(ops.len()).map_err(|_| WireError)?.put(&mut data)?;
    for op in ops {
        op.put(&mut data)?;
    }
    builder.put(&mut data)?;
    Ok(data)
}

pub fn decode(mut input: &[u8], count: usize) -> Option<(Vec<Op>, ScriptBuilder)> {
    let ops = Vec::<Op>::get(&mut input)?;
    if ops.len() != count {
        return None;
    }
    let builder = ScriptBuilder::get(&mut input)?;
    input.is_empty().then_some((ops, builder))
}
