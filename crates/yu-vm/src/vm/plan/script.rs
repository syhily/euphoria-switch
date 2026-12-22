mod call;
mod loop_fill;
mod lower;

use rustc_hash::FxHashMap;
use yu_diag::Diag;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::LoopFrame;
use crate::vm::VmError;
use crate::vm::handlers::NEST_LIMIT;
use crate::vm::plan::CallArg;
use crate::vm::plan::CallArgExpr;
use crate::vm::plan::CallPlan;
use crate::vm::plan::CgArg;
use crate::vm::plan::DirectExpr;
use crate::vm::plan::ExprOp;
use crate::vm::plan::ExprRef;
use crate::vm::plan::NumberedLayers;
use crate::vm::plan::Op;
use crate::vm::plan::Plan;
use crate::vm::plan::StrPart;
use crate::vm::plan::VarInfoPlan;
#[cfg(yu_aot)]
use crate::vm::plan::aot;
use crate::vm::plan::archive;
use crate::vm::plan::compile::CgActPlan;
use crate::vm::plan::compile::LoopFillPlan;

pub struct CompiledScript {
    pub(crate) from_archive: bool,
    pub(crate) windows: archive::WindowPlans,
    pub(crate) ops: Box<[Op]>,
    pub(crate) exprs: Box<[ExprOp]>,
    pub(crate) ints: Box<[i64]>,
    pub(crate) strs: Box<[u8]>,
    pub(crate) str_spans: Box<[(u32, u32)]>,
    pub(crate) str_parts: Box<[StrPart]>,
    pub(crate) calls: Box<[CallPlan]>,
    pub(crate) call_args: Box<[CallArg]>,
    pub(crate) cg_args: Box<[CgArg]>,
    pub(crate) cgacts: Box<[CgActPlan]>,
    pub(crate) varinfos: Box<[VarInfoPlan]>,
    pub(crate) loop_fills: Box<[LoopFillPlan]>,
    pub(super) row_copies: Box<[RowCopy]>,
    pub(super) numbered: Box<[NumberedLayers]>,
    pub(super) direct: Box<[DirectExpr]>,
    #[cfg(yu_aot)]
    pub(super) native: Box<[(aot::Dispatch, Op)]>,
    pub(crate) cmds: Box<[Option<Box<Cmd>>]>,
    pub(crate) failed: FxHashMap<u32, Diag>,
}

impl CompiledScript {
    #[inline]
    pub(super) fn str_bytes(&self, span: u16) -> &[u8] {
        let (start, len) = self.str_spans[usize::from(span)];
        let start = start as usize;
        &self.strs[start..start + len as usize]
    }
}

#[derive(Default)]
pub struct ScriptBuilder {
    pub exprs: Vec<ExprOp>,
    pub ints: Vec<i64>,
    pub strs: Vec<u8>,
    pub str_spans: Vec<(u32, u32)>,
    pub str_parts: Vec<StrPart>,
    pub calls: Vec<CallPlan>,
    pub call_args: Vec<CallArg>,
    pub cg_args: Vec<CgArg>,
    pub cgacts: Vec<CgActPlan>,
    pub varinfos: Vec<VarInfoPlan>,
    pub loop_fills: Vec<LoopFillPlan>,
    pub windows: archive::WindowPlans,
}

impl ScriptBuilder {
    pub fn new() -> Self {
        Self {
            str_spans: vec![(0, 0)],
            ..Default::default()
        }
    }

    pub(super) fn add_int(&mut self, value: i64) -> Option<ExprOp> {
        if let Ok(small) = i32::try_from(value) {
            return Some(ExprOp::ConstI32(small));
        }
        let idx = u32::try_from(self.ints.len()).ok()?;
        self.ints.push(value);
        Some(ExprOp::ConstPool(idx))
    }

    pub(super) fn add_str(&mut self, bytes: &[u8]) -> Option<u16> {
        if bytes.is_empty() {
            return Some(0);
        }
        let span = u16::try_from(self.str_spans.len()).ok()?;
        let start = u32::try_from(self.strs.len()).ok()?;
        let len = u32::try_from(bytes.len()).ok()?;
        self.strs.extend_from_slice(bytes);
        self.str_spans.push((start, len));
        Some(span)
    }

    pub(super) fn checkpoint(&self) -> [usize; 6] {
        [
            self.exprs.len(),
            self.ints.len(),
            self.strs.len(),
            self.str_spans.len(),
            self.str_parts.len(),
            self.call_args.len(),
        ]
    }

    pub(super) fn rollback(&mut self, mark: [usize; 6]) {
        self.exprs.truncate(mark[0]);
        self.ints.truncate(mark[1]);
        self.strs.truncate(mark[2]);
        self.str_spans.truncate(mark[3]);
        self.str_parts.truncate(mark[4]);
        self.call_args.truncate(mark[5]);
    }
}

pub fn enter_loop(st: &mut ExecState, pc: u32, end_pc: u32, limit: i64) -> Result<Option<StepOutcome>, VmError> {
    if st.loops.len() >= NEST_LIMIT {
        return Err(crate::task::nesting_error("LOOP", st.loops.len(), NEST_LIMIT).into());
    }
    let limit = crate::vm::canonical_loop_limit(limit);
    st.loops.push(LoopFrame {
        body_pc: pc + 1,
        end_pc,
        limit,
        counter: 1,
        if_depth: st.if_stack.len(),
        base_a: st.base_a,
    });
    if limit == 0 {
        st.pc = end_pc;
    }
    Ok(Some(StepOutcome::Continue))
}

pub fn numbered_layers(ops: &[Op], builder: &ScriptBuilder, pc: usize) -> Option<NumberedLayers> {
    let Plan::Loop { limit, end_pc } = ops[pc].plan else {
        return None;
    };
    if end_pc as usize != pc + 2 || !matches!(ops.get(pc + 2)?.plan, Plan::LoopEnd) {
        return None;
    }
    let Plan::Cg {
        id_start,
        id_len: 3,
        idno_len: 0,
        args_start,
        args_len: 1,
        ..
    } = ops[pc + 1].plan
    else {
        return None;
    };
    let CgArg {
        slot,
        comp: 0,
        expr: CallArgExpr::Int(value),
    } = builder.cg_args[args_start as usize]
    else {
        return None;
    };
    let start = id_start as usize;
    let [
        StrPart::Lit(prefix),
        StrPart::Arr1(names, index),
        StrPart::Int(ExprRef::Const(tail)),
    ] = builder.str_parts[start..start + 3]
    else {
        return None;
    };
    let counter =
        |expr| matches!(expr,ExprRef::Code {start,len:1} if matches!(builder.exprs[start as usize],ExprOp::LoadLc));
    if !counter(index) || !counter(value) || names.space != VarSpace::Dollar {
        return None;
    }
    Some(NumberedLayers {
        limit,
        prefix,
        names,
        suffix: tail.to_string().into_bytes(),
        slot,
    })
}

#[derive(Clone)]
pub struct RowCopy {
    pub(super) column: VarRef,
    pub(super) src: VarRef,
    pub(super) dst: VarRef,
    pub(super) arrays: Box<[VarRef]>,
    pub(super) start: usize,
    pub(super) count: i32,
    pub(super) end_pc: u32,
}

impl RowCopy {
    pub fn apply(&self, store: &mut yu_model::value::VariableStore) -> bool {
        let (Some(src), Some(dst)) = (store.scalar_int(self.src), store.scalar_int(self.dst)) else {
            return false;
        };
        let (Ok(src), Ok(dst)) = (usize::try_from(src), usize::try_from(dst)) else {
            return false;
        };
        store.copy_int_rows(&self.arrays, src, dst, self.column, self.start, self.count as usize)
    }
}

pub fn row_copy_plan(ops: &[Op], exprs: &[ExprOp], pc: usize) -> Option<RowCopy> {
    use ExprOp::Bin;
    use ExprOp::ConstI32;
    use ExprOp::LoadArr2;
    use ExprOp::LoadLc;
    use ExprOp::LoadVar;

    let Plan::Loop {
        limit: ExprRef::Const(count @ 1..),
        end_pc,
    } = ops[pc].plan
    else {
        return None;
    };
    let body = ops.get(pc + 1..end_pc as usize)?;
    let (first, copies) = body.split_first()?;
    if copies.is_empty() || !matches!(ops.get(end_pc as usize)?.plan, Plan::LoopEnd) {
        return None;
    }
    let Plan::LetScalar {
        var: column,
        op: 0,
        value: ExprRef::Code { start, len },
    } = first.plan
    else {
        return None;
    };
    let start = start as usize;
    let offset = match &exprs[start..start + usize::from(len)] {
        [LoadLc] => 0,
        [LoadLc, ConstI32(n), Bin(0x2b)] => i64::from(*n),
        [LoadLc, ConstI32(n), Bin(0x2d)] => -i64::from(*n),
        _ => return None,
    };
    let mut rows = None;
    let mut arrays = Vec::new();
    for copy in copies {
        let Plan::LetArray {
            var,
            dims: 2,
            op: 0,
            code_start,
            code_len: 5,
        } = copy.plan
        else {
            return None;
        };
        let i = code_start as usize;
        let [LoadVar(dst), LoadVar(a), LoadVar(src), LoadVar(b), LoadArr2(array)] = &exprs[i..i + 5] else {
            return None;
        };
        if *a != column
            || *b != column
            || *array != var
            || *dst == column
            || *src == column
            || rows.is_some_and(|r| r != (*src, *dst))
        {
            return None;
        }
        rows = Some((*src, *dst));
        arrays.push(var);
    }
    let (src, dst) = rows?;
    Some(RowCopy {
        column,
        src,
        dst,
        arrays: arrays.into_boxed_slice(),
        start: usize::try_from(1 + offset).ok()?,
        count,
        end_pc,
    })
}
