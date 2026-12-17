use super::*;
use crate::sysvar_abi::sha256_hex;

trait Wire: Sized {
    fn put(&self, out: &mut Vec<u8>);
    fn get(input: &mut &[u8]) -> Option<Self>;
}

macro_rules! integer {
    ($($ty:ty),*) => {$(
        impl Wire for $ty {
            fn put(&self, out: &mut Vec<u8>) { out.extend_from_slice(&self.to_le_bytes()); }
            fn get(input: &mut &[u8]) -> Option<Self> {
                let (head, rest) = input.split_at_checked(size_of::<Self>())?;
                *input = rest;
                Some(Self::from_le_bytes(head.try_into().ok()?))
            }
        }
    )*};
}
integer!(u8, u16, u32, i32, i64);

impl Wire for bool {
    fn put(&self, out: &mut Vec<u8>) {
        (*self as u8).put(out);
    }
    fn get(input: &mut &[u8]) -> Option<Self> {
        match u8::get(input)? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
}
impl<T: Wire> Wire for Option<T> {
    fn put(&self, out: &mut Vec<u8>) {
        self.is_some().put(out);
        if let Some(v) = self {
            v.put(out);
        }
    }
    fn get(input: &mut &[u8]) -> Option<Self> {
        Some(if bool::get(input)? {
            Some(T::get(input)?)
        } else {
            None
        })
    }
}
impl<T: Wire> Wire for Vec<T> {
    fn put(&self, out: &mut Vec<u8>) {
        u32::try_from(self.len())
            .expect("AOT vector too long")
            .put(out);
        for v in self {
            v.put(out);
        }
    }
    fn get(input: &mut &[u8]) -> Option<Self> {
        let count = u32::get(input)? as usize;
        if count > input.len() {
            return None;
        }
        (0..count).map(|_| T::get(input)).collect()
    }
}
impl<T: Wire, const N: usize> Wire for [T; N] {
    fn put(&self, out: &mut Vec<u8>) {
        for value in self {
            value.put(out);
        }
    }

    fn get(input: &mut &[u8]) -> Option<Self> {
        let mut values = Vec::with_capacity(N);
        for _ in 0..N {
            values.push(T::get(input)?);
        }
        values.try_into().ok()
    }
}

impl Wire for (u32, u32) {
    fn put(&self, out: &mut Vec<u8>) {
        self.0.put(out);
        self.1.put(out);
    }
    fn get(input: &mut &[u8]) -> Option<Self> {
        Some((u32::get(input)?, u32::get(input)?))
    }
}
impl Wire for VarRef {
    fn put(&self, out: &mut Vec<u8>) {
        self.space.prefix().put(out);
        self.id.put(out);
    }
    fn get(input: &mut &[u8]) -> Option<Self> {
        Some(Self::new(
            VarSpace::from_prefix(u8::get(input)?),
            u16::get(input)?,
        ))
    }
}

macro_rules! record {
    ($ty:ident {$($field:ident),+}) => {
        impl Wire for $ty {
            fn put(&self,out:&mut Vec<u8>) {$(self.$field.put(out);)+}
            fn get(input:&mut &[u8])->Option<Self>{Some(Self{$($field:Wire::get(input)?),+})}
        }
    };
}
macro_rules! variants {
    ($ty:ident { $($tag:literal => $name:ident $(($($arg:ident),+))? $({$($field:ident),+})?),+ $(,)? }) => {
        impl Wire for $ty {
            fn put(&self, out:&mut Vec<u8>) {
                #[allow(unreachable_patterns)]
                match self {
                    $(Self::$name $(($($arg),+))? $({$($field),+})? => {
                        out.push($tag);
                        $($($arg.put(out);)+)?
                        $($($field.put(out);)+)?
                    },)+
                    _=>panic!("runtime specialization in build-time IR"),
                }
            }
            fn get(input:&mut &[u8])->Option<Self> {
                Some(match u8::get(input)? {
                    $($tag => Self::$name $(($(variants!(@read $arg input)),+))? $({$($field:Wire::get(input)?),+})?,)+
                    _=>return None,
                })
            }
        }
    };
    (@read $arg:ident $input:ident) => {Wire::get($input)?};
}

#[derive(Default)]
pub(in crate::vm) struct WindowPlans {
    spans: Vec<(u32, u32)>,
    records: Vec<u32>,
}

impl WindowPlans {
    #[cfg(yu_aot)]
    pub(super) fn len(&self) -> usize {
        self.spans.len()
    }

    #[cfg(any(not(target_os = "horizon"), test))]
    pub(super) fn push(&mut self, bytes: &[u8]) {
        let Ok(ops) = crate::expr::decode(bytes) else {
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

    pub(in crate::vm) fn materialize(
        &self,
        index: usize,
        bytes: &[u8],
    ) -> Option<std::rc::Rc<[RawInstr]>> {
        let &(start, count) = self.spans.get(index)?;
        if count == u32::MAX {
            return None;
        }
        let start = start as usize;
        let records = self
            .records
            .get(start..start.checked_add(count as usize)?)?;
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
variants!(ExprRef {0=>Const(n),1=>Var(v),2=>Code{start,len}});
variants!(StrPart {0=>Lit(n),1=>Var(v),2=>Arr1(v,i),3=>Pstr(i),4=>Rstr(i),5=>Tstr(i),6=>Int(i)});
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
});
variants!(Plan {
    0=>Generic,1=>Noop,2=>IfEnd,3=>IfBlend,4=>LoopEnd,5=>ElseAlways,
    6=>If{cond,else_pc,end_pc,fused_end_opcode},7=>ElseCond{cond,next_pc},8=>LoopInf{end_pc},9=>Loop{limit,end_pc},
    10=>LoopFill(index),11=>TransferRow{src,dst,src_row,dst_row,strings,count,assign,end},
    12=>LetScalar{var,op,value},13=>LetArray{var,dims,op,code_len,code_start},14=>LetStrLit{var,span},
    15=>LetStrVar{dst,src},16=>LetStrParts{var,start,len},17=>DeclareInt{var,init},18=>DeclareFloat{var,pool_idx},
    19=>DeclareStrLit{var,span},20=>DeclareStrVar{dst,src},21=>DeclareStrParts{var,start,len},
    22=>Cg{id_start,id_len,idno_start,idno_len,args_start,args_len,file_slot},23=>Go(label),24=>Gosub(index),
    25=>Return{rets_start,rets_len},26=>VarInfo(index),27=>Shift{var,pos,push},
    28=>CgAct(index),
});

pub(super) fn abi(vm: &Vm) -> String {
    let boot = &vm.tables.boot;
    let mut data = format!(
        "YUIR3:{:?}:{:?}:{:?}:{:?}",
        vm.script_codec, vm.semantics, boot.yscm.commands, boot.sysvars.decls
    )
    .into_bytes();
    for label in boot.labels.iter() {
        label.name_bytes.put(&mut data);
        label.script_id.put(&mut data);
        label.pc.put(&mut data);
        label.base_a.put(&mut data);
        label.base_b.put(&mut data);
    }
    sha256_hex(&data)
}

pub(super) fn fingerprint(script: &ScriptFile) -> String {
    let mut data = Vec::with_capacity(
        script.pool().len() + script.groups.len() * 4 + script.windows.len() * 12 + 16,
    );
    script.script_id.put(&mut data);
    script.version.put(&mut data);
    (script.groups.len() as u32).put(&mut data);
    (script.windows.len() as u32).put(&mut data);
    for g in &script.groups {
        g.opcode.put(&mut data);
        g.window_count.put(&mut data);
        g.param.put(&mut data);
    }
    for w in &script.windows {
        w.kind.put(&mut data);
        w.flag.put(&mut data);
        w.slot.put(&mut data);
        w.length.put(&mut data);
        w.offset.put(&mut data);
    }
    data.extend_from_slice(script.pool());
    sha256_hex(&data)
}

pub(super) fn encode(ops: &[Op], builder: &ScriptBuilder) -> Vec<u8> {
    let mut data = Vec::new();
    (ops.len() as u32).put(&mut data);
    for op in ops {
        op.put(&mut data);
    }
    builder.put(&mut data);
    data
}

pub(super) fn decode(mut input: &[u8], count: usize) -> Option<(Vec<Op>, ScriptBuilder)> {
    let ops = Vec::<Op>::get(&mut input)?;
    if ops.len() != count {
        return None;
    }
    let builder = ScriptBuilder::get(&mut input)?;
    input.is_empty().then_some((ops, builder))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn predecoded_windows_keep_offsets_and_distinguish_invalid_payloads() {
        let mut windows = WindowPlans::default();
        for bytes in [
            b"\x42\x01\x00\x03\x52\x00\x00".as_slice(),
            b"",
            b"\x4d\x08\x00\"a\"",
            b"\x42\x04",
        ] {
            let index = windows.spans.len();
            windows.push(bytes);
            let decoded = windows.materialize(index, bytes).map(|ops| ops.to_vec());
            assert_eq!(decoded, crate::expr::decode(bytes).ok());
        }
        assert!(windows.materialize(0, b"\x42").is_none());
        assert!(windows.materialize(4, b"").is_none());
    }

    #[test]
    fn archive_rejects_truncation_and_wrong_command_count() {
        let ops = [Op {
            opcode: 7,
            plan: Plan::LetScalar {
                var: VarRef::new(VarSpace::At, 1500),
                op: 1,
                value: ExprRef::Const(-3),
            },
        }];
        let bytes = encode(&ops, &ScriptBuilder::new());
        for n in 0..bytes.len() {
            assert!(decode(&bytes[..n], 1).is_none());
        }
        assert!(decode(&bytes, 0).is_none());
        let (ops, builder) = decode(&bytes, 1).unwrap();
        assert_eq!(encode(&ops, &builder), bytes);
    }
}
