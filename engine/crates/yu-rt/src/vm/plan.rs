mod aot;
mod archive;

use rustc_hash::FxHashMap;
use smallvec::{smallvec, SmallVec};
use yu_log::{Boundary, Diag};

use crate::event::{ArgValue, Domain};
use crate::expr::{ParamTy, RawInstr, SimpleExpr};
use crate::semantics::{RefIntParamMode, SjisCodeMode, WindowPayloadMode};
use crate::tables::{ScriptFile, WindowRec};
use crate::task::StepOutcome;
use crate::value::{ElemType, Value, VarRef, VarSpace};
use crate::{code, diag};

use super::handlers::helpers::{sp_trace, str_char_count_with};
use super::handlers::{HandlerKind, GOSUB_MAX_CALLS, NEST_LIMIT};
use super::{Cmd, ExecState, IfFrame, LabelTarget, LoopFrame, Vm, VmError};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum IntExpr {
    Const(i64),
    Var(VarRef),
    VarOpConst { var: VarRef, op: u8, value: i64 },
    ConstOpVar { value: i64, op: u8, var: VarRef },
    VarOpVar { lhs: VarRef, op: u8, rhs: VarRef },
}

#[derive(Clone, Copy)]
pub(super) enum ExprOp {
    ConstI32(i32),
    ConstPool(u32),
    LoadVar(VarRef),
    LoadArr1(VarRef),
    LoadArr2(VarRef),
    LoadArrN { var: VarRef, dims: u8 },
    LoadLc,
    LoadMouseX,
    LoadMouseY,
    LoadKeyCode(u16),
    LoadCountCode(u16),
    LoadPint,
    LoadRint,
    LoadPflg,
    LoadRflg,
    LoadTint,
    LoadInp,
    LoadSys(u16),
    LoadSysArr { id: u16, dims: u8 },
    Bin(u8),
    Neg,
    StrVarEqLit { var: u16, span: u16, ne: bool },
    StrVarEqVar { lhs: u16, rhs: u16, ne: bool },
    StrArr1EqLit { var: u16, span: u16, ne: bool },
    StrArr1EqVar { arr: u16, var: u16, ne: bool },
    StrArr1EqArr1 { lhs: u16, rhs: u16, ne: bool },
    StrSysEqLit { which: u8, span: u16, ne: bool },
    StrSysEqVar { which: u8, var: u16, ne: bool },
}

#[derive(Clone, Copy)]
enum DirectExpr {
    Arg {
        slot: u8,
        ret: bool,
    },
    Index(VarRef, VarRef),
    IndexedBinary(VarRef, VarRef, u8, i32),
    Either(VarRef, VarRef, i32),
    SelectedCell {
        row: VarRef,
        col: i32,
        array: VarRef,
        selector: VarRef,
        expected: i32,
    },
    LoopOffset(VarRef, i32),
    Filter {
        index: Option<VarRef>,
        tags: VarRef,
        tag: i32,
        values: VarRef,
        a: VarRef,
        b: VarRef,
    },
    Binary(VarRef, u8, VarRef),
    Immediate(VarRef, u8, i32),
    Range {
        index: VarRef,
        value: VarRef,
        low: VarRef,
        high: VarRef,
    },
}

impl DirectExpr {
    fn lower(code: &[ExprOp]) -> Option<Self> {
        use ExprOp::*;
        match *code {
            [ConstI32(n @ 1..=16), op @ (LoadPint | LoadRint)] => Some(Self::Arg {
                slot: (n - 1) as u8,
                ret: matches!(op, LoadRint),
            }),
            [LoadVar(i), LoadArr1(arr), ConstI32(n), Bin(op)] => {
                Some(Self::IndexedBinary(arr, i, op, n))
            }
            [LoadVar(a), ConstI32(x), Bin(0x3d), LoadVar(b), ConstI32(y), Bin(0x3d), Bin(0x7c)]
                if x == y =>
            {
                Some(Self::Either(a, b, x))
            }
            [LoadVar(row), ConstI32(col), LoadArr2(array), LoadVar(selector), ConstI32(expected), Bin(0x3d), Bin(0x2a)] => {
                Some(Self::SelectedCell {
                    row,
                    col,
                    array,
                    selector,
                    expected,
                })
            }
            [LoadVar(base), LoadLc, ConstI32(n), Bin(0x2d), Bin(0x2b)] => {
                Some(Self::LoopOffset(base, n))
            }
            [i, LoadArr1(tags), ConstI32(tag), Bin(0x3d), j, LoadArr1(values), LoadVar(a), Bin(0x3d), k, LoadArr1(other), LoadVar(b), Bin(0x3d), Bin(0x7c), Bin(0x26)]
                if values == other =>
            {
                let index = match (i, j, k) {
                    (LoadLc, LoadLc, LoadLc) => None,
                    (LoadVar(x), LoadVar(y), LoadVar(z)) if x == y && y == z => Some(x),
                    _ => return None,
                };
                Some(Self::Filter {
                    index,
                    tags,
                    tag,
                    values,
                    a,
                    b,
                })
            }
            [LoadVar(i), LoadArr1(arr)] => Some(Self::Index(arr, i)),
            [LoadVar(a), LoadVar(b), Bin(op)] => Some(Self::Binary(a, op, b)),
            [LoadVar(a), ConstI32(b), Bin(op)] => Some(Self::Immediate(a, op, b)),
            [LoadVar(a), ConstI32(b), Neg, Bin(op)] => {
                Some(Self::Immediate(a, op, b.checked_neg()?))
            }
            [LoadVar(index), LoadArr1(low), LoadVar(value), Bin(0x53), LoadVar(j), LoadArr1(high), LoadVar(v), Bin(0x5a), Bin(0x26)]
                if index == j && value == v =>
            {
                Some(Self::Range {
                    index,
                    value,
                    low,
                    high,
                })
            }
            _ => None,
        }
    }

    #[inline]
    fn eval(self, store: &crate::value::VariableStore, st: &ExecState) -> Option<i64> {
        match self {
            Self::Arg { slot, ret } => {
                let frame = st.frames.last()?;
                match &(if ret { &frame.ret } else { &frame.args })[usize::from(slot)] {
                    None => Some(0),
                    Some(Value::Int(n)) => Some(*n),
                    _ => None,
                }
            }
            Self::IndexedBinary(arr, i, op, n) => Some(int_binary(
                op,
                store.array_int_1d(arr, store.scalar_int(i)?)?,
                i64::from(n),
            )),
            Self::Either(a, b, n) => {
                let lhs = store.scalar_int(a)?;
                let rhs = store.scalar_int(b)?;
                Some(i64::from(lhs == i64::from(n) || rhs == i64::from(n)))
            }
            Self::SelectedCell {
                row,
                col,
                array,
                selector,
                expected,
            } => {
                let cell = store.array_int_2d(array, store.scalar_int(row)?, i64::from(col))?;
                Some(if store.scalar_int(selector)? == i64::from(expected) {
                    cell
                } else {
                    0
                })
            }
            Self::LoopOffset(base, n) => Some(
                store
                    .scalar_int(base)?
                    .wrapping_add(st.loops.last().map_or(0, |l| l.counter))
                    .wrapping_sub(i64::from(n)),
            ),
            Self::Filter {
                index,
                tags,
                tag,
                values,
                a,
                b,
            } => {
                let i = match index {
                    Some(var) => store.scalar_int(var)?,
                    None => st.loops.last().map_or(0, |l| l.counter),
                };
                let actual = store.array_int_1d(tags, i)?;
                let value = store.array_int_1d(values, i)?;
                let lhs = store.scalar_int(a)?;
                let rhs = store.scalar_int(b)?;
                Some(i64::from(
                    actual == i64::from(tag) && (value == lhs || value == rhs),
                ))
            }
            Self::Index(arr, i) => store.array_int_1d(arr, store.scalar_int(i)?),
            Self::Binary(a, op, b) => {
                Some(int_binary(op, store.scalar_int(a)?, store.scalar_int(b)?))
            }
            Self::Immediate(a, op, b) => Some(int_binary(op, store.scalar_int(a)?, i64::from(b))),
            Self::Range {
                index,
                value,
                low,
                high,
            } => {
                let i = store.scalar_int(index)?;
                let lo = store.array_int_1d(low, i)?;
                let x = store.scalar_int(value)?;
                let hi = store.array_int_1d(high, i)?;
                Some(i64::from(lo <= x && x <= hi))
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum ExprRef {
    Direct(u32),
    Const(i32),
    Var(VarRef),
    Code { start: u32, len: u16 },
}

#[derive(Clone, Copy)]
pub(super) enum StrPart {
    Lit(u16),
    Var(VarRef),
    Arr1(VarRef, ExprRef),
    Pstr(ExprRef),
    Rstr(ExprRef),
    Tstr(ExprRef),
    Int(ExprRef),
}

#[derive(Clone, Copy)]
pub(super) enum CallArgExpr {
    Int(ExprRef),
    StrLit(u16),
    StrVar(VarRef),
    StrParts { start: u32, len: u8 },
}

#[derive(Clone, Copy)]
pub(super) struct CallArg {
    idx: u8,
    ty: ParamTy,
    expr: CallArgExpr,
}

#[derive(Clone, Copy)]
pub(super) struct CallPlan {
    target: LabelTarget,
    args_start: u32,
    args_len: u8,
}

#[derive(Clone, Copy)]
pub(super) struct CgActPlan {
    id_starts: [u32; 4],
    id_lens: [u16; 4],
    id_slots: [u8; 4],
    idno_starts: [u32; 4],
    idno_lens: [u16; 4],
    idno_slots: [u8; 4],
    args_start: u32,
    args_len: u8,
}

#[derive(Clone, Copy)]
pub(super) enum VarInfoKind {
    Type,
    DimNum,
    DimSize(u8),
    Length,
    StrType,
    SearchInt {
        needle: ExprRef,
        start: Option<ExprRef>,
    },
    SearchStrLit {
        span: u16,
        start: Option<ExprRef>,
    },
    SearchStrParts {
        parts_start: u32,
        parts_len: u8,
        start: Option<ExprRef>,
    },
}

#[derive(Clone, Copy)]
pub(super) struct VarInfoPlan {
    set: VarRef,
    target: Option<VarRef>,
    kind: VarInfoKind,
}

#[derive(Clone, Copy)]
pub(super) enum LoopFillValue {
    Int(i64),
    Str(u16),
}

#[derive(Clone, Copy)]
pub(super) struct LoopFillPlan {
    limit: ExprRef,
    var: VarRef,
    row: Option<ExprRef>,
    lc_offset: i32,
    value: LoopFillValue,
    let_opcode: u8,
    loopend_opcode: u8,
}

#[derive(Clone, Copy)]
enum Plan {
    #[cfg(yu_aot)]
    Native(u32),
    Generic,
    Noop,
    IfEnd,
    IfBlend,
    LoopEnd,
    ElseAlways,
    If {
        cond: ExprRef,
        else_pc: u32,
        end_pc: u32,
        fused_end_opcode: u8,
    },
    ElseCond {
        cond: ExprRef,
        next_pc: u32,
    },
    LoopInf {
        end_pc: u32,
    },
    Loop {
        limit: ExprRef,
        end_pc: u32,
    },
    LoopFill(u32),
    NumberedLayers(u32),
    TransferRow {
        src: u16,
        dst: u16,
        src_row: u16,
        dst_row: u16,
        strings: bool,
        count: i32,
        assign: u8,
        end: u8,
    },
    RowCopy(u32),
    LetScalar {
        var: VarRef,
        op: u8,
        value: ExprRef,
    },
    LetArray {
        var: VarRef,
        dims: u8,
        op: u8,
        code_len: u16,
        code_start: u32,
    },
    LetStrLit {
        var: VarRef,
        span: u16,
    },
    LetStrVar {
        dst: VarRef,
        src: VarRef,
    },
    LetStrParts {
        var: VarRef,
        start: u32,
        len: u8,
    },
    DeclareInt {
        var: VarRef,
        init: ExprRef,
    },
    DeclareFloat {
        var: VarRef,
        pool_idx: u32,
    },
    DeclareStrLit {
        var: VarRef,
        span: u16,
    },
    DeclareStrVar {
        dst: VarRef,
        src: VarRef,
    },
    DeclareStrParts {
        var: VarRef,
        start: u32,
        len: u8,
    },
    Cg {
        id_start: u32,
        id_len: u16,
        idno_start: u32,
        idno_len: u16,
        args_start: u32,
        args_len: u8,
        file_slot: u8,
    },
    CgAct(u32),
    Go(LabelTarget),
    Gosub(u32),
    Return {
        rets_start: u32,
        rets_len: u8,
    },
    VarInfo(u32),
    Shift {
        var: VarRef,
        pos: u16,
        push: bool,
    },
}

#[derive(Clone, Copy)]
pub(crate) struct Op {
    pub(crate) opcode: u8,
    plan: Plan,
}

impl Op {
    pub(crate) const GENERIC: Op = Op {
        opcode: 0,
        plan: Plan::Generic,
    };
}

pub(super) struct CompiledScript {
    pub(super) from_archive: bool,
    pub(super) windows: archive::WindowPlans,
    pub(super) ops: Box<[Op]>,
    pub(super) exprs: Box<[ExprOp]>,
    pub(super) ints: Box<[i64]>,
    pub(super) strs: Box<[u8]>,
    pub(super) str_spans: Box<[(u32, u32)]>,
    pub(super) str_parts: Box<[StrPart]>,
    pub(super) calls: Box<[CallPlan]>,
    pub(super) call_args: Box<[CallArg]>,
    pub(super) cg_args: Box<[CgArg]>,
    pub(super) cgacts: Box<[CgActPlan]>,
    pub(super) varinfos: Box<[VarInfoPlan]>,
    pub(super) loop_fills: Box<[LoopFillPlan]>,
    row_copies: Box<[RowCopy]>,
    numbered: Box<[NumberedLayers]>,
    direct: Box<[DirectExpr]>,
    #[cfg(yu_aot)]
    native: Box<[(aot::Dispatch, Op)]>,
    pub(super) cmds: Box<[Option<Box<Cmd>>]>,
    pub(super) failed: FxHashMap<u32, Diag>,
}

impl CompiledScript {
    #[inline]
    fn str_bytes(&self, span: u16) -> &[u8] {
        let (start, len) = self.str_spans[usize::from(span)];
        let start = start as usize;
        &self.strs[start..start + len as usize]
    }
}

#[derive(Clone, Copy)]
pub(super) struct CgArg {
    slot: u8,
    comp: u8,
    expr: CallArgExpr,
}

#[derive(Default)]
struct ScriptBuilder {
    exprs: Vec<ExprOp>,
    ints: Vec<i64>,
    strs: Vec<u8>,
    str_spans: Vec<(u32, u32)>,
    str_parts: Vec<StrPart>,
    calls: Vec<CallPlan>,
    call_args: Vec<CallArg>,
    cg_args: Vec<CgArg>,
    cgacts: Vec<CgActPlan>,
    varinfos: Vec<VarInfoPlan>,
    loop_fills: Vec<LoopFillPlan>,
    windows: archive::WindowPlans,
}

impl ScriptBuilder {
    fn new() -> Self {
        Self {
            str_spans: vec![(0, 0)],
            ..Default::default()
        }
    }

    fn add_int(&mut self, value: i64) -> Option<ExprOp> {
        if let Ok(small) = i32::try_from(value) {
            return Some(ExprOp::ConstI32(small));
        }
        let idx = u32::try_from(self.ints.len()).ok()?;
        self.ints.push(value);
        Some(ExprOp::ConstPool(idx))
    }

    fn add_str(&mut self, bytes: &[u8]) -> Option<u16> {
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

    fn checkpoint(&self) -> [usize; 6] {
        [
            self.exprs.len(),
            self.ints.len(),
            self.strs.len(),
            self.str_spans.len(),
            self.str_parts.len(),
            self.call_args.len(),
        ]
    }

    fn rollback(&mut self, mark: [usize; 6]) {
        self.exprs.truncate(mark[0]);
        self.ints.truncate(mark[1]);
        self.strs.truncate(mark[2]);
        self.str_spans.truncate(mark[3]);
        self.str_parts.truncate(mark[4]);
        self.call_args.truncate(mark[5]);
    }
}

#[derive(Clone, Copy)]
enum SymVal {
    Int,
    Ref(VarRef),
    StrVar(u16),
    StrLit(u16),
    StrArr1(u16),
    StrSys(u8),
}

enum StrTerm {
    Parts(SmallVec<[StrPart; 8]>),
    IntSpan(usize, usize),
    Ref(VarRef, usize),
}

const EVAL_STACK_CAP: usize = 16;

impl Vm {
    fn plain_var(&self, var: VarRef) -> bool {
        matches!(var.space, VarSpace::At | VarSpace::Dollar) && var.id >= self.sys_count
    }

    fn int_expr_of(&self, simple: SimpleExpr) -> Option<IntExpr> {
        let plain = |var: VarRef| self.plain_var(var);
        Some(match simple {
            SimpleExpr::Const(value) => IntExpr::Const(value),
            SimpleExpr::Var(var) if plain(var) => IntExpr::Var(var),
            SimpleExpr::VarOpConst { var, op, value } if plain(var) => {
                IntExpr::VarOpConst { var, op, value }
            }
            SimpleExpr::ConstOpVar { value, op, var } if plain(var) => {
                IntExpr::ConstOpVar { value, op, var }
            }
            SimpleExpr::VarOpVar { lhs, op, rhs } if plain(lhs) && plain(rhs) => {
                IntExpr::VarOpVar { lhs, op, rhs }
            }
            _ => return None,
        })
    }

    pub(super) fn window_int_expr(&self, simple: Option<SimpleExpr>) -> Option<IntExpr> {
        self.int_expr_of(simple?)
    }

    fn decode_window_strict(&self, payload: Option<&[u8]>) -> Option<Vec<RawInstr>> {
        let bytes = payload?;
        if (self.semantics.window_payload == WindowPayloadMode::RecordDelimited || self.data_loose)
            && bytes.first() == Some(&0x4d)
            && crate::expr::window_literal_unclosed(bytes, self.script_codec)
        {
            return None;
        }
        crate::expr::decode(bytes).ok()
    }

    fn decode_str_literal(&self, instrs: &[RawInstr]) -> Option<Vec<u8>> {
        let [ins] = instrs else { return None };
        if ins.op != 0x4d {
            return None;
        }
        crate::expr::decode_string_literal_with(&ins.payload, self.script_codec).ok()
    }

    fn str_sys_kind(&self, id: u16) -> Option<u8> {
        match self.tables.boot.sysvars.get(id)?.name.as_str() {
            "_PSTR" => Some(0),
            "_RSTR" => Some(1),
            "_TSTR" => Some(2),
            _ => None,
        }
    }

    fn compile_str_expr_checked(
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

    fn materialize_expr(&self, expr: ExprRef, builder: &mut ScriptBuilder) -> Option<(u32, u16)> {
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
    fn compile_str_expr(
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

    fn compile_rpn_into(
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

    fn compile_expr_instrs(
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

    fn compile_expr_payload(
        &self,
        payload: Option<&[u8]>,
        builder: &mut ScriptBuilder,
    ) -> Option<ExprRef> {
        let instrs = self.decode_window_strict(payload)?;
        self.compile_expr_instrs(&instrs, builder)
    }

    fn sys_scalar_op(&self, id: u16) -> Option<ExprOp> {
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

    fn sys_array_op(&self, id: u16, dims: u8) -> Option<ExprOp> {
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

    fn lower_script(&self, script_id: u32) -> (Vec<Op>, ScriptBuilder) {
        let count = self
            .tables
            .script(script_id)
            .map_or(0, ScriptFile::group_count);
        let mut builder = ScriptBuilder::new();
        let mut ops = Vec::with_capacity(count);
        if let Some(script) = self.tables.script(script_id) {
            for pc in 0..count {
                ops.push(self.compile_op_in(script, script_id, pc as u32, &mut builder));
            }
        }
        fuse_if_end_ops(&mut ops);
        (ops, builder)
    }

    pub(super) fn compile_script(&mut self, script_id: u32) -> CompiledScript {
        #[cfg(yu_aot)]
        let archived = aot::load(self, script_id);
        #[cfg(not(yu_aot))]
        let archived = None;
        let from_archive = archived.is_some();
        if from_archive {
            self.aot_stats.loaded_scripts += 1;
        } else {
            self.aot_stats.lowered_scripts += 1;
        }
        let (mut ops, builder) = archived.unwrap_or_else(|| self.lower_script(script_id));
        let count = ops.len();
        let mut row_copies = Vec::new();
        let mut numbered = Vec::new();
        for pc in 0..ops.len() {
            if let Some(plan) = numbered_layers(&ops, &builder, pc) {
                ops[pc].plan = Plan::NumberedLayers(numbered.len() as u32);
                numbered.push(plan);
            } else if let Some(plan) = row_copy_plan(&ops, &builder.exprs, pc) {
                ops[pc].plan = Plan::RowCopy(row_copies.len() as u32);
                row_copies.push(plan);
            }
        }
        #[cfg(yu_aot)]
        let native = if from_archive {
            aot::install(script_id, &mut ops, &builder, &row_copies)
        } else {
            Box::default()
        };
        let mut direct = Vec::new();
        if self.other.is_none() {
            for op in &mut ops {
                let expr = match &mut op.plan {
                    Plan::LetScalar { value, .. } => value,
                    Plan::DeclareInt { init, .. } => init,
                    Plan::If { cond, .. } | Plan::ElseCond { cond, .. } => cond,
                    _ => continue,
                };
                if let ExprRef::Code { start, len } = *expr {
                    let start = start as usize;
                    if let Some(simple) =
                        DirectExpr::lower(&builder.exprs[start..start + len as usize])
                    {
                        *expr = ExprRef::Direct(direct.len() as u32);
                        direct.push(simple);
                    }
                }
            }
        }
        CompiledScript {
            from_archive,
            windows: builder.windows,
            #[cfg(yu_aot)]
            native,
            direct: direct.into_boxed_slice(),
            row_copies: row_copies.into_boxed_slice(),
            numbered: numbered.into_boxed_slice(),
            ops: ops.into_boxed_slice(),
            exprs: builder.exprs.into_boxed_slice(),
            ints: builder.ints.into_boxed_slice(),
            strs: builder.strs.into_boxed_slice(),
            str_spans: builder.str_spans.into_boxed_slice(),
            str_parts: builder.str_parts.into_boxed_slice(),
            calls: builder.calls.into_boxed_slice(),
            call_args: builder.call_args.into_boxed_slice(),
            cg_args: builder.cg_args.into_boxed_slice(),
            cgacts: builder.cgacts.into_boxed_slice(),
            varinfos: builder.varinfos.into_boxed_slice(),
            loop_fills: builder.loop_fills.into_boxed_slice(),
            cmds: std::iter::repeat_with(|| None).take(count).collect(),
            failed: FxHashMap::default(),
        }
    }

    fn compile_op_in(
        &self,
        script: &ScriptFile,
        script_id: u32,
        pc: u32,
        builder: &mut ScriptBuilder,
    ) -> Op {
        let mut op = Op::GENERIC;
        let Some(group) = script.group(pc as usize) else {
            return op;
        };
        op.opcode = group.opcode;
        let Some(kind) = self.handler_of.get(usize::from(group.opcode)).copied() else {
            return op;
        };
        if self
            .translation
            .as_ref()
            .is_some_and(|table| table.has_literals(script_id, pc))
        {
            return op;
        }
        let windows = script.group_windows(pc as usize);
        let payload = |w: &WindowRec| -> Option<&[u8]> { script.window_payload(w) };
        op.plan = match kind {
            HandlerKind::Noop => Plan::Noop,
            HandlerKind::Ifend => Plan::IfEnd,
            HandlerKind::Ifblend => Plan::IfBlend,
            HandlerKind::Loopend => Plan::LoopEnd,
            HandlerKind::If if windows.len() >= 3 => self
                .compile_expr_payload(payload(&windows[0]), builder)
                .map(|cond| Plan::If {
                    cond,
                    else_pc: windows[1].length,
                    end_pc: windows[2].length,
                    fused_end_opcode: 0,
                })
                .unwrap_or(Plan::Generic),
            HandlerKind::Else => {
                if windows.is_empty() {
                    Plan::Noop
                } else if windows.len() >= 3 {
                    if windows[0].length == 0 {
                        Plan::ElseAlways
                    } else {
                        self.compile_expr_payload(payload(&windows[0]), builder)
                            .map(|cond| Plan::ElseCond {
                                cond,
                                next_pc: windows[1].length,
                            })
                            .unwrap_or(Plan::Generic)
                    }
                } else {
                    Plan::Generic
                }
            }
            HandlerKind::Loop if windows.len() >= 2 => {
                if windows[0].length == 0 {
                    Plan::LoopInf {
                        end_pc: windows[1].length,
                    }
                } else if let Some(limit) = self.compile_expr_payload(payload(&windows[0]), builder)
                {
                    let end_pc = windows[1].length;
                    self.compile_loop_fill(script, script_id, pc, end_pc, limit, builder)
                        .unwrap_or(Plan::Loop { limit, end_pc })
                } else {
                    Plan::Generic
                }
            }
            HandlerKind::Let if windows.len() == 2 => self
                .compile_let(
                    payload(&windows[0]),
                    (windows[0].slot >> 8) as u8,
                    payload(&windows[1]),
                    builder,
                )
                .unwrap_or(Plan::Generic),
            HandlerKind::Declare if !windows.is_empty() => self
                .compile_declare(group.opcode, windows, script, builder)
                .unwrap_or(Plan::Generic),
            HandlerKind::Domain(Domain::Graphics)
                if self
                    .tables
                    .boot
                    .yscm
                    .command(group.opcode)
                    .is_some_and(|d| matches!(d.name.as_str(), "CG" | "CGACT"))
                    && !windows.is_empty() =>
            {
                if self
                    .tables
                    .boot
                    .yscm
                    .command(group.opcode)
                    .is_some_and(|d| d.name == "CG")
                {
                    self.compile_cg(group.opcode, windows, script, builder)
                } else {
                    self.compile_cgact(group.opcode, windows, script, builder)
                }
                .unwrap_or(Plan::Generic)
            }
            HandlerKind::Go if !windows.is_empty() => (|| {
                let instrs = self.decode_window_strict(payload(&windows[0]))?;
                let name = self.decode_str_literal(&instrs)?;
                if name.is_empty() {
                    return None;
                }
                Some(Plan::Go(self.find_label_target(&name)?))
            })()
            .unwrap_or(Plan::Generic),
            HandlerKind::Gosub if !windows.is_empty() => {
                let call_translated = self
                    .translation
                    .as_ref()
                    .is_some_and(|table| table.has_call(script_id, pc));
                if call_translated {
                    Plan::Generic
                } else {
                    self.compile_gosub(group.opcode, windows, script, builder)
                        .unwrap_or(Plan::Generic)
                }
            }
            HandlerKind::Return => self
                .compile_return(group.opcode, windows, script, builder)
                .unwrap_or(Plan::Generic),
            HandlerKind::Varact => self
                .compile_shift(group.opcode, windows, script)
                .unwrap_or(Plan::Generic),
            HandlerKind::Varinfo => self
                .compile_varinfo(group.opcode, windows, script, builder)
                .unwrap_or(Plan::Generic),
            _ => Plan::Generic,
        };
        op
    }

    fn is_lc_instr(&self, ins: &RawInstr) -> bool {
        ins.op == 0x48
            && var_of_instr(ins).is_some_and(|v| {
                v.id < self.sys_count
                    && self
                        .tables
                        .boot
                        .sysvars
                        .get(v.id)
                        .is_some_and(|d| d.name == "_LC")
            })
    }

    fn parse_lc_index(&self, instrs: &[RawInstr]) -> Option<i32> {
        match instrs {
            [a] if self.is_lc_instr(a) => Some(0),
            [a, b, op] if self.is_lc_instr(a) && op.op == 0x2b => {
                let Value::Int(v) = crate::expr::const_value_instrs(std::slice::from_ref(b))?
                else {
                    return None;
                };
                i32::try_from(v).ok()
            }
            [a, b, op] if self.is_lc_instr(a) && op.op == 0x2d => {
                let Value::Int(v) = crate::expr::const_value_instrs(std::slice::from_ref(b))?
                else {
                    return None;
                };
                i32::try_from(v.checked_neg()?).ok()
            }
            _ => None,
        }
    }

    fn compile_loop_fill(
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
        if self.handler_of.get(usize::from(let_group.opcode)).copied() != Some(HandlerKind::Let)
            || self.handler_of.get(usize::from(end_group.opcode)).copied()
                != Some(HandlerKind::Loopend)
        {
            return None;
        }
        if let Some(table) = self.translation.as_ref() {
            if table.has_literals(script_id, body_pc) || table.has_literals(script_id, end_pc) {
                return None;
            }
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

        let Some(rhs_instrs) = self.decode_window_strict(script.window_payload(&let_windows[1]))
        else {
            builder.rollback(mark);
            return None;
        };
        if let (
            ExprRef::Const(count @ 1..),
            Some(ExprRef::Var(dst_row)),
            0,
            [array, index, comma, column, close],
        ) = (limit, row, lc_offset, rhs_instrs.as_slice())
        {
            if matches!(array.op, 0x56 | 0x76)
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
        }
        let value = match var.space {
            VarSpace::At => {
                let v = match rhs_instrs.as_slice() {
                    [a] => match crate::expr::const_value_instrs(std::slice::from_ref(a)) {
                        Some(Value::Int(v)) => Some(v),
                        _ => None,
                    },
                    [a, neg] if neg.op == 0x52 => {
                        match crate::expr::const_value_instrs(std::slice::from_ref(a)) {
                            Some(Value::Int(v)) => Some(v.wrapping_neg()),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                let Some(v) = v else {
                    builder.rollback(mark);
                    return None;
                };
                LoopFillValue::Int(v)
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

    fn compile_cg(
        &self,
        opcode: u8,
        windows: &[WindowRec],
        script: &ScriptFile,
        builder: &mut ScriptBuilder,
    ) -> Option<Plan> {
        let decl = self.tables.boot.yscm.command(opcode)?;
        let mark = builder.checkpoint();
        let args_start = u32::try_from(builder.cg_args.len()).ok()?;
        let mut id: Option<(u32, u16)> = None;
        let mut idno = (0u32, 0u16);
        let mut file_slot = u8::MAX;
        for w in windows {
            if w.length == 0 {
                continue;
            }
            let name = decl
                .params
                .get(usize::from(w.kind))
                .map(|p| p.name.as_str())
                .filter(|n| !n.is_empty())?;
            let comp = (w.slot >> 8) as u32;
            if comp > 2 {
                builder.rollback(mark);
                return None;
            }
            let instrs = self.decode_window_strict(script.window_payload(w))?;
            match name {
                "ID" => {
                    let (start, len) = self.compile_str_expr_checked(&instrs, builder)?;
                    id = Some((start, u16::from(len)));
                }
                "IDNO" => {
                    idno =
                        self.materialize_expr(self.compile_expr_instrs(&instrs, builder)?, builder)?
                }
                _ => {
                    if name == "FILE" {
                        file_slot = w.kind;
                    }
                    let int_mark = builder.checkpoint();
                    let expr = match self.compile_expr_instrs(&instrs, builder) {
                        Some(e) => CallArgExpr::Int(e),
                        None => {
                            builder.rollback(int_mark);
                            if let Some(bytes) = self.decode_str_literal(&instrs) {
                                CallArgExpr::StrLit(builder.add_str(&bytes)?)
                            } else if let Some(var) = crate::expr::single_value_var(&instrs) {
                                if var.space == VarSpace::Dollar && var.id >= self.sys_count {
                                    CallArgExpr::StrVar(var)
                                } else {
                                    builder.rollback(mark);
                                    return None;
                                }
                            } else {
                                let (start, len) =
                                    self.compile_str_expr_checked(&instrs, builder)?;
                                CallArgExpr::StrParts { start, len }
                            }
                        }
                    };
                    builder.cg_args.push(CgArg {
                        slot: w.kind,
                        comp: comp as u8,
                        expr,
                    });
                }
            }
        }
        let len = builder.cg_args.len() - args_start as usize;
        let Some(args_len) = u8::try_from(len).ok() else {
            builder.rollback(mark);
            return None;
        };
        let (id_start, id_len) = id?;
        Some(Plan::Cg {
            id_start,
            id_len,
            idno_start: idno.0,
            idno_len: idno.1,
            args_start,
            args_len,
            file_slot,
        })
    }

    fn compile_cgact(
        &self,
        opcode: u8,
        windows: &[WindowRec],
        script: &ScriptFile,
        builder: &mut ScriptBuilder,
    ) -> Option<Plan> {
        let decl = self.tables.boot.yscm.command(opcode)?;
        let mark = builder.checkpoint();
        let args_mark = builder.cg_args.len();
        let result = (|| {
            let args_start = u32::try_from(builder.cg_args.len()).ok()?;
            let mut id_starts = [0u32; 4];
            let mut id_lens = [0u16; 4];
            let mut id_slots = [0u8; 4];
            let mut idno_starts = [0u32; 4];
            let mut idno_lens = [0u16; 4];
            let mut idno_slots = [0u8; 4];
            for w in windows {
                if w.length == 0 {
                    continue;
                }
                let name = decl
                    .params
                    .get(usize::from(w.kind))
                    .map(|p| p.name.as_str())
                    .filter(|n| !n.is_empty())?;
                let comp = (w.slot >> 8) as u32;
                if comp > 2 {
                    return None;
                }
                let instrs = self.decode_window_strict(script.window_payload(w))?;
                let id_index = match name {
                    "ID" => Some(0),
                    "ID2" => Some(1),
                    "ID3" => Some(2),
                    "ID4" => Some(3),
                    _ => None,
                };
                if let Some(index) = id_index {
                    if id_lens[index] != 0 {
                        return None;
                    }
                    let (start, len) = self.compile_str_expr_checked(&instrs, builder)?;
                    id_starts[index] = start;
                    id_lens[index] = u16::from(len);
                    id_slots[index] = w.kind;
                    continue;
                }
                let idno_index = match name {
                    "IDNO" => Some(0),
                    "IDNO2" => Some(1),
                    "IDNO3" => Some(2),
                    "IDNO4" => Some(3),
                    _ => None,
                };
                if let Some(index) = idno_index {
                    if idno_lens[index] != 0 {
                        return None;
                    }
                    let (start, len) = self
                        .materialize_expr(self.compile_expr_instrs(&instrs, builder)?, builder)?;
                    idno_starts[index] = start;
                    idno_lens[index] = len;
                    idno_slots[index] = w.kind;
                    continue;
                }
                let int_mark = builder.checkpoint();
                let expr = match self.compile_expr_instrs(&instrs, builder) {
                    Some(e) => CallArgExpr::Int(e),
                    None => {
                        builder.rollback(int_mark);
                        if let Some(bytes) = self.decode_str_literal(&instrs) {
                            CallArgExpr::StrLit(builder.add_str(&bytes)?)
                        } else if let Some(var) = crate::expr::single_value_var(&instrs) {
                            if var.space == VarSpace::Dollar && var.id >= self.sys_count {
                                CallArgExpr::StrVar(var)
                            } else {
                                return None;
                            }
                        } else {
                            let (start, len) = self.compile_str_expr_checked(&instrs, builder)?;
                            CallArgExpr::StrParts { start, len }
                        }
                    }
                };
                builder.cg_args.push(CgArg {
                    slot: w.kind,
                    comp: comp as u8,
                    expr,
                });
            }
            if id_lens[0] == 0 {
                return None;
            }
            let args_len = u8::try_from(builder.cg_args.len() - args_start as usize).ok()?;
            let index = u32::try_from(builder.cgacts.len()).ok()?;
            builder.cgacts.push(CgActPlan {
                id_starts,
                id_lens,
                id_slots,
                idno_starts,
                idno_lens,
                idno_slots,
                args_start,
                args_len,
            });
            Some(Plan::CgAct(index))
        })();
        if result.is_none() {
            builder.rollback(mark);
            builder.cg_args.truncate(args_mark);
        }
        result
    }

    fn compile_let(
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

    fn compile_declare(
        &self,
        opcode: u8,
        windows: &[WindowRec],
        script: &ScriptFile,
        builder: &mut ScriptBuilder,
    ) -> Option<Plan> {
        let ty = match self
            .tables
            .boot
            .yscm
            .command(opcode)
            .map(|decl| decl.name.as_str())
        {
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

    fn compile_call_arg(
        &self,
        opcode: u8,
        w: &WindowRec,
        script: &ScriptFile,
        builder: &mut ScriptBuilder,
    ) -> Option<CallArg> {
        let (n, ty) = self.param_plan(opcode, w.kind);
        if !(1..=16).contains(&n) {
            return None;
        }
        let idx = (n - 1) as u8;
        let instrs = self.decode_window_strict(script.window_payload(w))?;
        let expr = match ty {
            ParamTy::Int | ParamTy::Raw => {
                CallArgExpr::Int(self.compile_expr_instrs(&instrs, builder)?)
            }
            ParamTy::Str => {
                if let Some(bytes) = self.decode_str_literal(&instrs) {
                    CallArgExpr::StrLit(builder.add_str(&bytes)?)
                } else if let Some(var) = crate::expr::single_value_var(&instrs) {
                    if var.space == VarSpace::Dollar && var.id >= self.sys_count {
                        CallArgExpr::StrVar(var)
                    } else {
                        return None;
                    }
                } else {
                    let (start, len) = self.compile_str_expr_checked(&instrs, builder)?;
                    CallArgExpr::StrParts { start, len }
                }
            }
            ParamTy::Float => return None,
        };
        Some(CallArg { idx, ty, expr })
    }

    fn compile_gosub(
        &self,
        opcode: u8,
        windows: &[WindowRec],
        script: &ScriptFile,
        builder: &mut ScriptBuilder,
    ) -> Option<Plan> {
        let w0 = self.decode_window_strict(script.window_payload(&windows[0]))?;
        let name = self.decode_str_literal(&w0)?;
        if name.is_empty() {
            return None;
        }
        let target = self.find_label_target(&name)?;
        let mark = builder.checkpoint();
        let args_start = builder.call_args.len();
        for w in &windows[1..] {
            if w.length == 0 {
                continue;
            }
            match self.compile_call_arg(opcode, w, script, builder) {
                Some(arg) => builder.call_args.push(arg),
                None => {
                    builder.call_args.truncate(args_start);
                    builder.rollback(mark);
                    return None;
                }
            }
        }
        let args_len = builder.call_args.len() - args_start;
        if args_len > 16 {
            builder.call_args.truncate(args_start);
            builder.rollback(mark);
            return None;
        }
        let call_idx = u32::try_from(builder.calls.len()).ok()?;
        let args_start_u32 = u32::try_from(args_start).ok()?;
        builder.calls.push(CallPlan {
            target,
            args_start: args_start_u32,
            args_len: args_len as u8,
        });
        Some(Plan::Gosub(call_idx))
    }

    fn compile_return(
        &self,
        opcode: u8,
        windows: &[WindowRec],
        script: &ScriptFile,
        builder: &mut ScriptBuilder,
    ) -> Option<Plan> {
        let mark = builder.checkpoint();
        let rets_start = builder.call_args.len();
        for w in windows {
            if w.length == 0 {
                continue;
            }
            match self.compile_call_arg(opcode, w, script, builder) {
                Some(arg) => builder.call_args.push(arg),
                None => {
                    builder.call_args.truncate(rets_start);
                    builder.rollback(mark);
                    return None;
                }
            }
        }
        let rets_len = builder.call_args.len() - rets_start;
        if rets_len > 16 {
            builder.call_args.truncate(rets_start);
            builder.rollback(mark);
            return None;
        }
        let rets_start_u32 = u32::try_from(rets_start).ok()?;
        Some(Plan::Return {
            rets_start: rets_start_u32,
            rets_len: rets_len as u8,
        })
    }

    fn compile_shift(
        &self,
        opcode: u8,
        windows: &[WindowRec],
        script: &ScriptFile,
    ) -> Option<Plan> {
        let [set, action] = windows else { return None };
        if set.kind != 0 || action.kind < 2 || set.length == 0 || action.length == 0 {
            return None;
        }
        let params = &self.tables.boot.yscm.command(opcode)?.params;
        let push = match params.get(usize::from(action.kind))?.name.as_str() {
            "PUSH" => true,
            "POP" => false,
            _ => return None,
        };
        let var = crate::expr::single_var(&self.decode_window_strict(script.window_payload(set))?)?;
        let pos = crate::expr::single_value_var(
            &self.decode_window_strict(script.window_payload(action))?,
        )?;
        if !self.plain_var(var) || !self.plain_var(pos) || pos.space != VarSpace::At {
            return None;
        }
        Some(Plan::Shift {
            var,
            pos: pos.id,
            push,
        })
    }

    fn compile_varinfo(
        &self,
        opcode: u8,
        windows: &[WindowRec],
        script: &ScriptFile,
        builder: &mut ScriptBuilder,
    ) -> Option<Plan> {
        let decl = self.tables.boot.yscm.command(opcode)?;
        let sjis_inert = self.semantics.varinfo_sjis == SjisCodeMode::Inert;
        let utf8_active = self.script_codec == yu_format::Codec::Utf8;

        let mut set: Option<VarRef> = None;
        let mut target: Option<VarRef> = None;
        let mut query: Option<&str> = None;
        let mut int_win: Option<&WindowRec> = None;
        let mut str_win: Option<&WindowRec> = None;
        let mut no_win: Option<&WindowRec> = None;

        for w in windows {
            if w.length == 0 {
                continue;
            }
            match w.kind {
                0 => {
                    let instrs = self.decode_window_strict(script.window_payload(w))?;
                    let var = crate::expr::single_var(&instrs)?;
                    if !self.plain_var(var) {
                        return None;
                    }
                    set = Some(var);
                }
                1 => {
                    let instrs = self.decode_window_strict(script.window_payload(w))?;
                    let var = crate::expr::single_var(&instrs)?;
                    if var.space != VarSpace::At || var.id < self.sys_count {
                        return None;
                    }
                    target = Some(var);
                }
                slot => {
                    let name = decl
                        .params
                        .get(usize::from(slot))
                        .map(|p| p.name.as_str())?;
                    match name {
                        "INT" => int_win = Some(w),
                        "STR" => str_win = Some(w),
                        "NO" => no_win = Some(w),
                        "FLT" | "NO2" => return None,
                        _ => {
                            let is_helper = (name == "UTF8CODE" && !utf8_active)
                                || (sjis_inert && name == "SJISCODE");
                            let instrs = self.decode_window_strict(script.window_payload(w))?;
                            let Value::Int(n) = crate::expr::const_value_instrs(&instrs)? else {
                                return None;
                            };
                            if is_helper {
                                if n != 0 {
                                    return None;
                                }
                            } else if query.is_none() && n != 0 {
                                query = Some(name);
                            }
                        }
                    }
                }
            }
        }

        let set = set?;
        let query = query?;
        let mark = builder.checkpoint();
        let kind = match query {
            "TYPE" => VarInfoKind::Type,
            "DIMNUM" => VarInfoKind::DimNum,
            name if name.starts_with("DIMSIZE") => {
                let k = match name.strip_prefix("DIMSIZE") {
                    None | Some("") => 1usize,
                    Some(digits) => digits.parse::<usize>().ok()?,
                };
                let dim = u8::try_from(k.checked_sub(1)?).ok()?;
                VarInfoKind::DimSize(dim)
            }
            "LENGTH" if set.space == VarSpace::Dollar => VarInfoKind::Length,
            "STRTYPE" if set.space == VarSpace::Dollar => VarInfoKind::StrType,
            "SEARCH" => {
                let start = match no_win {
                    None => None,
                    Some(w) => match self.compile_expr_payload(script.window_payload(w), builder) {
                        Some(expr) => Some(expr),
                        None => {
                            builder.rollback(mark);
                            return None;
                        }
                    },
                };
                if set.space == VarSpace::At {
                    let w = int_win?;
                    let needle = match self.compile_expr_payload(script.window_payload(w), builder)
                    {
                        Some(expr) => expr,
                        None => {
                            builder.rollback(mark);
                            return None;
                        }
                    };
                    VarInfoKind::SearchInt { needle, start }
                } else if set.space == VarSpace::Dollar {
                    let w = str_win?;
                    let instrs = match self.decode_window_strict(script.window_payload(w)) {
                        Some(list) => list,
                        None => {
                            builder.rollback(mark);
                            return None;
                        }
                    };
                    if let Some(bytes) = self.decode_str_literal(&instrs) {
                        let Some(span) = builder.add_str(&bytes) else {
                            builder.rollback(mark);
                            return None;
                        };
                        VarInfoKind::SearchStrLit { span, start }
                    } else if let Some((parts_start, parts_len)) =
                        self.compile_str_expr_checked(&instrs, builder)
                    {
                        VarInfoKind::SearchStrParts {
                            parts_start,
                            parts_len,
                            start,
                        }
                    } else {
                        builder.rollback(mark);
                        return None;
                    }
                } else {
                    builder.rollback(mark);
                    return None;
                }
            }
            _ => {
                builder.rollback(mark);
                return None;
            }
        };

        let idx = u32::try_from(builder.varinfos.len()).ok()?;
        builder.varinfos.push(VarInfoPlan { set, target, kind });
        Some(Plan::VarInfo(idx))
    }

    pub(super) fn eval_int_expr(&self, expr: IntExpr) -> Option<i64> {
        let read = |var: VarRef| self.store.scalar_int(var);
        Some(match expr {
            IntExpr::Const(value) => value,
            IntExpr::Var(var) => read(var)?,
            IntExpr::VarOpConst { var, op, value } => int_binary(op, read(var)?, value),
            IntExpr::ConstOpVar { value, op, var } => int_binary(op, value, read(var)?),
            IntExpr::VarOpVar { lhs, op, rhs } => int_binary(op, read(lhs)?, read(rhs)?),
        })
    }

    #[inline]
    fn str_sys_slice<'a>(&self, st: &'a ExecState, which: u8, n: i64) -> Option<&'a [u8]> {
        if !(1..=16).contains(&n) {
            return None;
        }
        let idx = (n - 1) as usize;
        match which {
            0 => {
                if self.other.is_some() {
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
                if self.other.is_some() {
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

    fn eval_compiled_cg_arg(
        &self,
        st: &ExecState,
        script_id: u32,
        arg: &CgArg,
    ) -> Option<ArgValue> {
        let table = self.compiled.get(script_id as usize)?.as_ref()?;
        let value = match arg.expr {
            CallArgExpr::Int(expr) => Value::Int(self.eval_expr_ref(st, script_id, expr)?),
            CallArgExpr::StrLit(span) => Value::Str(table.str_bytes(span).to_vec()),
            CallArgExpr::StrVar(var) => Value::Str(self.store.scalar_str(var)?.to_vec()),
            CallArgExpr::StrParts { start: ps, len: pl } => {
                let mut buf = Vec::new();
                self.eval_str_parts_into(st, script_id, ps, pl, &mut buf)
                    .then_some(())
                    .or(None)?;
                Value::Str(buf)
            }
        };
        let (value, offset) = match (arg.comp, value) {
            (2, Value::Int(n)) => (Value::Int(n.wrapping_neg()), true),
            (2, Value::Float(f)) => (Value::Float(-f), true),
            (c, other) => (other, matches!(c, 1 | 2)),
        };
        Some(ArgValue {
            slot: arg.slot,
            value,
            reference: None,
            offset,
            compound: arg.comp,
        })
    }

    fn apply_compiled_varinfo(&mut self, st: &ExecState, script_id: u32, index: u32) -> bool {
        let plan = self.compiled[script_id as usize]
            .as_ref()
            .expect("script compiled")
            .varinfos[index as usize];
        let result: i64 = match plan.kind {
            VarInfoKind::Type => {
                let Some((ty, _)) = self.store.shape(plan.set) else {
                    return false;
                };
                match ty {
                    ElemType::Int => 1,
                    ElemType::Float => 2,
                    ElemType::Str => 3,
                }
            }
            VarInfoKind::DimNum => {
                let Some((_, dims)) = self.store.shape(plan.set) else {
                    return false;
                };
                dims.len() as i64
            }
            VarInfoKind::DimSize(dim) => {
                let Some((_, dims)) = self.store.shape(plan.set) else {
                    return false;
                };
                let Some(&d) = dims.get(usize::from(dim)) else {
                    return false;
                };
                d as i64
            }
            VarInfoKind::Length => {
                let Some(bytes) = self.store.scalar_str(plan.set) else {
                    return false;
                };
                str_char_count_with(self.script_codec, bytes) as i64
            }
            VarInfoKind::StrType => {
                let Some(bytes) = self.store.scalar_str(plan.set) else {
                    return false;
                };
                let Some(&first) = bytes.first() else {
                    return false;
                };
                if self.script_codec.is_lead(first) {
                    2
                } else {
                    1
                }
            }
            VarInfoKind::SearchInt { needle, start } => {
                let Some(needle) = self.eval_expr_ref(st, script_id, needle) else {
                    return false;
                };
                let start = match start {
                    None => 0usize,
                    Some(expr) => {
                        let Some(n) = self.eval_expr_ref(st, script_id, expr) else {
                            return false;
                        };
                        n.max(0) as usize
                    }
                };
                let Some(found) = self.store.search_1d_int(plan.set, start, needle) else {
                    return false;
                };
                found.map_or(-1, |i| i as i64)
            }
            VarInfoKind::SearchStrLit { span, start } => {
                let start = match start {
                    None => 0usize,
                    Some(expr) => {
                        let Some(n) = self.eval_expr_ref(st, script_id, expr) else {
                            return false;
                        };
                        n.max(0) as usize
                    }
                };
                let table = self.compiled[script_id as usize]
                    .as_ref()
                    .expect("script compiled");
                let Some(found) = self
                    .store
                    .search_1d_str(plan.set, start, table.str_bytes(span))
                else {
                    return false;
                };
                found.map_or(-1, |i| i as i64)
            }
            VarInfoKind::SearchStrParts {
                parts_start,
                parts_len,
                start,
            } => {
                let start = match start {
                    None => 0usize,
                    Some(expr) => {
                        let Some(n) = self.eval_expr_ref(st, script_id, expr) else {
                            return false;
                        };
                        n.max(0) as usize
                    }
                };
                let mut scratch = std::mem::take(&mut self.str_scratch);
                let built =
                    self.eval_str_parts_into(st, script_id, parts_start, parts_len, &mut scratch);
                let found = if built {
                    self.store.search_1d_str(plan.set, start, &scratch)
                } else {
                    None
                };
                self.str_scratch = scratch;
                let Some(found) = found else {
                    return false;
                };
                found.map_or(-1, |i| i as i64)
            }
        };
        if let Some(target) = plan.target {
            if !self.store.write_scalar_int_op(target, 0, result) {
                return false;
            }
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_compiled_cg(
        &mut self,
        st: &ExecState,
        script_id: u32,
        pc: u32,
        id_start: u32,
        id_len: u16,
        idno_start: u32,
        idno_len: u16,
        args_start: u32,
        args_len: u8,
        file_slot: u8,
    ) -> bool {
        if self.other.is_some() || self.graphics_host.is_none() {
            return false;
        }
        let table = self.compiled[script_id as usize]
            .as_ref()
            .expect("script compiled");
        let mut id_buf = std::mem::take(&mut self.str_scratch);
        let built = self.eval_str_parts_into(st, script_id, id_start, id_len as u8, &mut id_buf);
        let idno_value = if idno_len == 0 {
            Some(None)
        } else {
            self.eval_expr_stack_at(st, script_id, idno_start, idno_len)
                .map(Some)
        };
        let mut args = std::mem::take(&mut self.domain_args_scratch);
        args.clear();
        let start = args_start as usize;
        let ok = built
            && idno_value.is_some()
            && (|| -> Option<()> {
                for arg in &table.cg_args[start..start + usize::from(args_len)] {
                    args.push(self.eval_compiled_cg_arg(st, script_id, arg)?);
                }
                Some(())
            })()
            .is_some();
        if !ok {
            id_buf.clear();
            self.str_scratch = id_buf;
            args.clear();
            self.domain_args_scratch = args;
            return false;
        }
        self.note_cg_asset_size_slot(file_slot, &args);
        let frame = self.frame;
        if let Some(host) = self.graphics_host.as_mut() {
            host.apply_cg(
                &id_buf,
                idno_value.flatten(),
                &args,
                frame,
                Some(script_id),
                Some(pc),
            );
        }
        id_buf.clear();
        self.str_scratch = id_buf;
        args.clear();
        self.domain_args_scratch = args;
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_compiled_cgact(
        &mut self,
        st: &ExecState,
        script_id: u32,
        pc: u32,
        index: u32,
    ) -> bool {
        if self.other.is_some() || self.graphics_host.is_none() {
            return false;
        }
        let Some(CgActPlan {
            id_starts,
            id_lens,
            id_slots,
            idno_starts,
            idno_lens,
            idno_slots,
            args_start,
            args_len,
        }) = self
            .compiled
            .get(script_id as usize)
            .and_then(Option::as_ref)
            .and_then(|table| table.cgacts.get(index as usize))
            .copied()
        else {
            return false;
        };
        let mut ids: [Vec<u8>; 4] = Default::default();
        for (index, (&start, &len)) in id_starts.iter().zip(&id_lens).enumerate() {
            if len != 0
                && !self.eval_str_parts_into(st, script_id, start, len as u8, &mut ids[index])
            {
                return false;
            }
        }
        let mut idnos = [None; 4];
        for (index, (&start, &len)) in idno_starts.iter().zip(&idno_lens).enumerate() {
            if len != 0 {
                let Some(value) = self.eval_expr_stack_at(st, script_id, start, len) else {
                    return false;
                };
                idnos[index] = Some(value);
            }
        }
        let mut args = std::mem::take(&mut self.domain_args_scratch);
        args.clear();
        let ok = (|| -> Option<()> {
            for index in 0..4 {
                if id_lens[index] != 0 {
                    args.push(ArgValue {
                        slot: id_slots[index],
                        value: Value::Str(std::mem::take(&mut ids[index])),
                        reference: None,
                        offset: false,
                        compound: 0,
                    });
                }
            }
            for index in 0..4 {
                if idno_lens[index] != 0 {
                    args.push(ArgValue {
                        slot: idno_slots[index],
                        value: Value::Int(idnos[index]?),
                        reference: None,
                        offset: false,
                        compound: 0,
                    });
                }
            }
            let table = self.compiled.get(script_id as usize)?.as_ref()?;
            let start = args_start as usize;
            for arg in &table.cg_args[start..start + usize::from(args_len)] {
                args.push(self.eval_compiled_cg_arg(st, script_id, arg)?);
            }
            Some(())
        })()
        .is_some();
        if !ok || args.iter().any(|arg| arg.compound > 2) {
            args.clear();
            self.domain_args_scratch = args;
            return false;
        }
        let frame = self.frame;
        if let Some(host) = self.graphics_host.as_mut() {
            host.apply_domain(
                Domain::Graphics,
                "CGACT",
                &args,
                frame,
                Some(script_id),
                Some(pc),
            );
        }
        args.clear();
        self.domain_args_scratch = args;
        true
    }

    fn eval_str_parts_into(
        &self,
        st: &ExecState,
        script_id: u32,
        start: u32,
        len: u8,
        buf: &mut Vec<u8>,
    ) -> bool {
        buf.clear();
        let Some(table) = self
            .compiled
            .get(script_id as usize)
            .and_then(Option::as_ref)
        else {
            return false;
        };
        let start = start as usize;
        let parts = &table.str_parts[start..start + usize::from(len)];
        for &part in parts {
            match part {
                StrPart::Lit(span) => buf.extend_from_slice(table.str_bytes(span)),
                StrPart::Var(var) => {
                    let Some(bytes) = self.store.scalar_str(var) else {
                        return false;
                    };
                    buf.extend_from_slice(bytes);
                }
                StrPart::Arr1(var, idx_expr) => {
                    let Some(idx) = self.eval_expr_ref(st, script_id, idx_expr) else {
                        return false;
                    };
                    let Some(bytes) = self.store.array_str_1d(var, idx) else {
                        return false;
                    };
                    buf.extend_from_slice(bytes);
                }
                StrPart::Pstr(idx_expr) => {
                    let Some(n) = self.eval_expr_ref(st, script_id, idx_expr) else {
                        return false;
                    };
                    let Some(bytes) = self.str_sys_slice(st, 0, n) else {
                        return false;
                    };
                    buf.extend_from_slice(bytes);
                }
                StrPart::Rstr(idx_expr) => {
                    let Some(n) = self.eval_expr_ref(st, script_id, idx_expr) else {
                        return false;
                    };
                    let Some(bytes) = self.str_sys_slice(st, 1, n) else {
                        return false;
                    };
                    buf.extend_from_slice(bytes);
                }
                StrPart::Tstr(idx_expr) => {
                    let Some(n) = self.eval_expr_ref(st, script_id, idx_expr) else {
                        return false;
                    };
                    let Some(bytes) = self.str_sys_slice(st, 2, n) else {
                        return false;
                    };
                    buf.extend_from_slice(bytes);
                }
                StrPart::Int(expr) => {
                    let Some(value) = self.eval_expr_ref(st, script_id, expr) else {
                        return false;
                    };
                    push_i64_decimal(buf, value);
                }
            }
        }
        true
    }

    #[inline]
    fn eval_expr_stack_at(
        &self,
        st: &ExecState,
        script_id: u32,
        start: u32,
        len: u16,
    ) -> Option<i64> {
        let mut stack = [0i64; EVAL_STACK_CAP];
        let sp = self.eval_expr_stack(st, script_id, start, len, &mut stack)?;
        (sp == 1).then_some(stack[0])
    }

    #[inline]
    fn eval_expr_ref(&self, st: &ExecState, script_id: u32, expr: ExprRef) -> Option<i64> {
        match expr {
            ExprRef::Direct(i) => {
                let expr = self.compiled.get(script_id as usize)?.as_ref()?.direct[i as usize];
                if self.other.is_some() && matches!(expr, DirectExpr::Arg { .. }) {
                    return None;
                }
                expr.eval(&self.store, st)
            }
            ExprRef::Const(v) => Some(i64::from(v)),
            ExprRef::Var(var) => self.store.scalar_int(var),
            ExprRef::Code { start, len } => {
                let mut stack = [0i64; EVAL_STACK_CAP];
                let sp = self.eval_expr_stack(st, script_id, start, len, &mut stack)?;
                (sp == 1).then_some(stack[0])
            }
        }
    }

    fn eval_expr_stack(
        &self,
        st: &ExecState,
        script_id: u32,
        start: u32,
        len: u16,
        stack: &mut [i64; EVAL_STACK_CAP],
    ) -> Option<usize> {
        let table = self.compiled.get(script_id as usize)?.as_ref()?;
        let start = start as usize;
        let ops = &table.exprs[start..start + usize::from(len)];
        let mut sp = 0usize;
        for &op in ops {
            match op {
                ExprOp::ConstI32(v) => {
                    stack[sp] = i64::from(v);
                    sp += 1;
                }
                ExprOp::ConstPool(idx) => {
                    stack[sp] = table.ints[idx as usize];
                    sp += 1;
                }
                ExprOp::LoadVar(var) => {
                    stack[sp] = self.store.scalar_int(var)?;
                    sp += 1;
                }
                ExprOp::LoadArr1(var) => {
                    let idx = stack[sp - 1];
                    stack[sp - 1] = self.store.array_int_1d(var, idx)?;
                }
                ExprOp::LoadArr2(var) => {
                    let i1 = stack[sp - 1];
                    let i0 = stack[sp - 2];
                    sp -= 1;
                    stack[sp - 1] = self.store.array_int_2d(var, i0, i1)?;
                }
                ExprOp::LoadArrN { var, dims } => {
                    let d = usize::from(dims);
                    let base = sp - d;
                    let v = self.store.array_int_nd(var, &stack[base..sp])?;
                    stack[base] = v;
                    sp = base + 1;
                }
                ExprOp::LoadLc => {
                    stack[sp] = st.loops.last().map_or(0, |l| l.counter);
                    sp += 1;
                }
                ExprOp::LoadMouseX => {
                    stack[sp] = self.input.cursor().0;
                    sp += 1;
                }
                ExprOp::LoadMouseY => {
                    stack[sp] = self.input.cursor().1;
                    sp += 1;
                }
                ExprOp::LoadKeyCode(code) => {
                    stack[sp] = self.input.counter_code(i64::from(code));
                    sp += 1;
                }
                ExprOp::LoadCountCode(code) => {
                    stack[sp] = self.input.count_code(code);
                    sp += 1;
                }
                ExprOp::LoadPint => {
                    if self.other.is_some() {
                        return None;
                    }
                    let n = stack[sp - 1];
                    if !(1..=16).contains(&n) {
                        return None;
                    }
                    let frame = st.frames.last()?;
                    let v = match &frame.args[(n - 1) as usize] {
                        None => 0,
                        Some(Value::Int(i)) => *i,
                        _ => return None,
                    };
                    stack[sp - 1] = v;
                }
                ExprOp::LoadRint => {
                    if self.other.is_some() {
                        return None;
                    }
                    let n = stack[sp - 1];
                    if !(1..=16).contains(&n) {
                        return None;
                    }
                    let frame = st.frames.last()?;
                    let v = match &frame.ret[(n - 1) as usize] {
                        None => 0,
                        Some(Value::Int(i)) => *i,
                        _ => return None,
                    };
                    stack[sp - 1] = v;
                }
                ExprOp::LoadPflg => {
                    if self.other.is_some() {
                        return None;
                    }
                    let n = stack[sp - 1];
                    if !(1..=16).contains(&n) {
                        return None;
                    }
                    stack[sp - 1] = st
                        .frames
                        .last()
                        .map_or(0, |f| i64::from(f.arg_flags[(n - 1) as usize]));
                }
                ExprOp::LoadRflg => {
                    if self.other.is_some() {
                        return None;
                    }
                    let n = stack[sp - 1];
                    if !(1..=16).contains(&n) {
                        return None;
                    }
                    stack[sp - 1] = st
                        .frames
                        .last()
                        .map_or(0, |f| i64::from(f.ret_flags[(n - 1) as usize]));
                }
                ExprOp::LoadTint => {
                    let n = stack[sp - 1];
                    if !(1..=16).contains(&n) {
                        return None;
                    }
                    stack[sp - 1] = st.task_ints[(n - 1) as usize];
                }
                ExprOp::LoadInp => {
                    let idx = stack[sp - 1];
                    stack[sp - 1] = self.input.inp(idx).ok()?;
                }
                ExprOp::LoadSys(id) => {
                    if self.other.is_some() {
                        return None;
                    }
                    let v = crate::sysvar::read(self, st, VarRef::new(VarSpace::At, id), &[])
                        .ok()?
                        .as_int()?;
                    stack[sp] = v;
                    sp += 1;
                }
                ExprOp::LoadSysArr { id, dims } => {
                    if self.other.is_some() {
                        return None;
                    }
                    let d = usize::from(dims);
                    let base = sp - d;
                    let v = crate::sysvar::read(
                        self,
                        st,
                        VarRef::new(VarSpace::At, id),
                        &stack[base..sp],
                    )
                    .ok()?
                    .as_int()?;
                    stack[base] = v;
                    sp = base + 1;
                }
                ExprOp::Bin(bop) => {
                    let rhs = stack[sp - 1];
                    let lhs = stack[sp - 2];
                    sp -= 1;
                    stack[sp - 1] = int_binary(bop, lhs, rhs);
                }
                ExprOp::Neg => {
                    stack[sp - 1] = stack[sp - 1].wrapping_neg();
                }
                ExprOp::StrVarEqLit { var, span, ne } => {
                    let a = self.store.scalar_str(VarRef::new(VarSpace::Dollar, var))?;
                    let eq = a == table.str_bytes(span);
                    stack[sp] = i64::from(eq ^ ne);
                    sp += 1;
                }
                ExprOp::StrVarEqVar { lhs, rhs, ne } => {
                    let a = self.store.scalar_str(VarRef::new(VarSpace::Dollar, lhs))?;
                    let b = self.store.scalar_str(VarRef::new(VarSpace::Dollar, rhs))?;
                    stack[sp] = i64::from((a == b) ^ ne);
                    sp += 1;
                }
                ExprOp::StrArr1EqLit { var, span, ne } => {
                    let idx = stack[sp - 1];
                    let a = self
                        .store
                        .array_str_1d(VarRef::new(VarSpace::Dollar, var), idx)?;
                    let eq = a == table.str_bytes(span);
                    stack[sp - 1] = i64::from(eq ^ ne);
                }
                ExprOp::StrArr1EqVar { arr, var, ne } => {
                    let idx = stack[sp - 1];
                    let a = self
                        .store
                        .array_str_1d(VarRef::new(VarSpace::Dollar, arr), idx)?;
                    let b = self.store.scalar_str(VarRef::new(VarSpace::Dollar, var))?;
                    stack[sp - 1] = i64::from((a == b) ^ ne);
                }
                ExprOp::StrArr1EqArr1 { lhs, rhs, ne } => {
                    let ridx = stack[sp - 1];
                    let lidx = stack[sp - 2];
                    sp -= 1;
                    let a = self
                        .store
                        .array_str_1d(VarRef::new(VarSpace::Dollar, lhs), lidx)?;
                    let b = self
                        .store
                        .array_str_1d(VarRef::new(VarSpace::Dollar, rhs), ridx)?;
                    stack[sp - 1] = i64::from((a == b) ^ ne);
                }
                ExprOp::StrSysEqLit { which, span, ne } => {
                    let n = stack[sp - 1];
                    let a = self.str_sys_slice(st, which, n)?;
                    let eq = a == table.str_bytes(span);
                    stack[sp - 1] = i64::from(eq ^ ne);
                }
                ExprOp::StrSysEqVar { which, var, ne } => {
                    let n = stack[sp - 1];
                    let a = self.str_sys_slice(st, which, n)?;
                    let b = self.store.scalar_str(VarRef::new(VarSpace::Dollar, var))?;
                    stack[sp - 1] = i64::from((a == b) ^ ne);
                }
            }
        }
        Some(sp)
    }

    fn eval_call_arg_value(
        &self,
        st: &mut ExecState,
        script_id: u32,
        arg: CallArg,
    ) -> Option<Value> {
        let table = self.compiled.get(script_id as usize)?.as_ref()?;
        let _ = arg.ty;
        Some(match arg.expr {
            CallArgExpr::Int(expr) => Value::Int(self.eval_expr_ref(st, script_id, expr)?),
            CallArgExpr::StrLit(span) => {
                let mut buf = st.take_str_buf();
                buf.clear();
                buf.extend_from_slice(table.str_bytes(span));
                Value::Str(buf)
            }
            CallArgExpr::StrVar(var) => {
                let bytes = self.store.scalar_str(var)?;
                let mut buf = st.take_str_buf();
                buf.clear();
                buf.extend_from_slice(bytes);
                Value::Str(buf)
            }
            CallArgExpr::StrParts { start: ps, len: pl } => {
                let mut buf = st.take_str_buf();
                if !self.eval_str_parts_into(st, script_id, ps, pl, &mut buf) {
                    st.recycle_str_buf(buf);
                    return None;
                }
                Value::Str(buf)
            }
        })
    }

    #[inline]
    fn fast_jump(
        &mut self,
        st: &mut ExecState,
        to_script: u32,
        to_pc: u32,
        base_a: u8,
    ) -> Result<(), VmError> {
        let index = to_script as usize;
        let count = match self.compiled.get(index).and_then(Option::as_ref) {
            Some(table) => {
                let count = table.ops.len();
                if let Some(result) = self.other_on_script_loaded(to_script) {
                    result?;
                }
                count
            }
            None => {
                self.ensure_script(to_script)?;
                self.compiled[index]
                    .as_ref()
                    .expect("script compiled above")
                    .ops
                    .len()
            }
        };
        if to_pc as usize >= count {
            return Err(diag::fatal(
                code::rt::LABEL,
                Boundary::Script,
                format!("jump target s{to_script} pc={to_pc} exceeds the script's {count} groups"),
            )
            .into());
        }
        st.script_id = to_script;
        st.pc = to_pc;
        st.base_a = base_a;
        Ok(())
    }

    #[inline(always)]
    pub(super) fn run_op(
        &mut self,
        st: &mut ExecState,
        script_id: u32,
        pc: u32,
        op: Op,
    ) -> Result<Option<StepOutcome>, VmError> {
        match op.plan {
            Plan::Generic => Ok(None),
            Plan::Noop => Ok(Some(StepOutcome::Continue)),
            Plan::IfEnd => {
                if st.if_stack.pop().is_none() {
                    return Err(diag::fatal(
                        code::rt::CMD_WINDOWS,
                        Boundary::Script,
                        format!("IFEND without a matching IF (s{script_id} pc={pc})"),
                    )
                    .into());
                }
                st.base_a = st.if_stack.len() as u8;
                Ok(Some(StepOutcome::Continue))
            }
            Plan::IfBlend => {
                let top = *st.if_stack.last().ok_or_else(|| {
                    diag::fatal(
                        code::rt::CMD_WINDOWS,
                        Boundary::Script,
                        "IFBLEND without a matching IF",
                    )
                })?;
                st.pc = top.end_pc;
                Ok(Some(StepOutcome::Continue))
            }
            Plan::LoopEnd => {
                let Some(top) = st.loops.last().copied() else {
                    return Err(diag::fatal(
                        code::rt::CMD_WINDOWS,
                        Boundary::Script,
                        format!("LOOPEND without a matching LOOP (s{script_id} pc={pc})"),
                    )
                    .into());
                };
                let counter = top.counter + 1;
                if crate::vm::loop_continues(top.limit, counter) {
                    if let Some(f) = st.loops.last_mut() {
                        f.counter = counter;
                    }
                    if st.if_stack.len() > top.if_depth {
                        st.if_stack.truncate(top.if_depth);
                    }
                    st.base_a = top.base_a;
                    st.pc = top.body_pc;
                } else {
                    st.loops.pop();
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::ElseAlways => {
                if st.if_stack.is_empty() {
                    return Err(diag::fatal(
                        code::rt::CMD_WINDOWS,
                        Boundary::Script,
                        "ELSE without a matching IF (engine-family error)",
                    )
                    .into());
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::If {
                cond,
                else_pc,
                end_pc,
                fused_end_opcode,
            } => {
                let Some(truthy) = self.eval_expr_ref(st, script_id, cond).map(|v| v != 0) else {
                    return Ok(None);
                };
                if !truthy
                    && skip_fused_if_end(
                        st,
                        &mut self.command_hits,
                        &mut self.fused_commands,
                        end_pc,
                        fused_end_opcode,
                    )
                {
                    return Ok(Some(StepOutcome::Continue));
                }
                if st.if_stack.len() >= NEST_LIMIT {
                    return Err(
                        crate::task::nesting_error("IF", st.if_stack.len(), NEST_LIMIT).into(),
                    );
                }
                st.if_stack.push(IfFrame {
                    entry_pc: pc,
                    end_pc,
                    base_a: st.base_a,
                    loop_depth: st.loops.len(),
                });
                st.base_a = st.if_stack.len() as u8;
                if truthy {
                    return Ok(Some(StepOutcome::Continue));
                }
                let to = if else_pc != 0 { else_pc } else { end_pc };
                if to == 0 {
                    return Err(diag::fatal(
                        code::rt::CMD_WINDOWS,
                        Boundary::Script,
                        "the IF false-branch target is 0 (neither an ELSE target nor an exit was given)",
                    )
                    .into());
                }
                st.pc = to;
                Ok(Some(StepOutcome::Continue))
            }
            Plan::ElseCond { cond, next_pc } => {
                let top = *st.if_stack.last().ok_or_else(|| {
                    diag::fatal(
                        code::rt::CMD_WINDOWS,
                        Boundary::Script,
                        "ELSE without a matching IF (engine-family error)",
                    )
                })?;
                let Some(truthy) = self.eval_expr_ref(st, script_id, cond).map(|v| v != 0) else {
                    return Ok(None);
                };
                if !truthy {
                    st.pc = if next_pc != 0 { next_pc } else { top.end_pc };
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::LoopInf { end_pc } => {
                if st.loops.len() >= NEST_LIMIT {
                    return Err(
                        crate::task::nesting_error("LOOP", st.loops.len(), NEST_LIMIT).into(),
                    );
                }
                st.loops.push(LoopFrame {
                    body_pc: pc + 1,
                    end_pc,
                    limit: -1,
                    counter: 1,
                    if_depth: st.if_stack.len(),
                    base_a: st.base_a,
                });
                Ok(Some(StepOutcome::Continue))
            }
            Plan::Loop { limit, end_pc } => {
                let Some(limit) = self.eval_expr_ref(st, script_id, limit) else {
                    return Ok(None);
                };
                enter_loop(st, pc, end_pc, limit)
            }
            Plan::LetScalar {
                var,
                op: compound_op,
                value,
            } => {
                let Some(v) = self.eval_expr_ref(st, script_id, value) else {
                    return Ok(None);
                };
                if !self.store.write_scalar_int_op(var, compound_op, v) {
                    return Ok(None);
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::DeclareInt { var, init } => {
                let Some(v) = self.eval_expr_ref(st, script_id, init) else {
                    return Ok(None);
                };
                self.store.reset_scalar_int(var, v);
                Ok(Some(StepOutcome::Continue))
            }
            _ => self.run_complex_op(st, script_id, pc, op),
        }
    }

    fn run_complex_op(
        &mut self,
        st: &mut ExecState,
        script_id: u32,
        pc: u32,
        op: Op,
    ) -> Result<Option<StepOutcome>, VmError> {
        match op.plan {
            #[cfg(yu_aot)]
            Plan::Native(index) => {
                let (_, original) = self.compiled[script_id as usize]
                    .as_ref()
                    .expect("compiled script")
                    .native[index as usize];
                self.run_op(st, script_id, pc, original)
            }
            Plan::NumberedLayers(index) => {
                let table = self.compiled[script_id as usize]
                    .as_ref()
                    .expect("compiled loop");
                let plan = &table.numbered[index as usize];
                let Some(limit) = self.eval_expr_ref(st, script_id, plan.limit) else {
                    return Ok(None);
                };
                if let (Some(extra), Some(host), Some(slot)) = (
                    &mut self.fused_commands,
                    &mut self.graphics_host,
                    self.store.slot(plan.names),
                ) {
                    if let ([len], crate::value::SlotData::Str(values), Ok(count)) =
                        (slot.dims.as_slice(), &slot.storage, usize::try_from(limit))
                    {
                        if count > 0
                            && count < *len
                            && count < values.len()
                            && st.loops.len() < NEST_LIMIT
                        {
                            host.apply_numbered_cg(crate::event::NumberedCg {
                                prefix: table.str_bytes(plan.prefix),
                                names: &values[1..=count],
                                suffix: &plan.suffix,
                                slot: plan.slot,
                                frame: self.frame,
                                script: script_id,
                                pc: pc + 1,
                            });
                            for op in &table.ops[pc as usize + 1..=pc as usize + 2] {
                                self.command_hits.add(op.opcode, count as u64);
                            }
                            *extra += count * 2;
                            st.pc = pc + 3;
                            return Ok(Some(StepOutcome::Continue));
                        }
                    }
                }
                enter_loop(st, pc, pc + 2, limit)
            }
            Plan::TransferRow {
                src,
                dst,
                src_row,
                dst_row,
                strings,
                count,
                assign,
                end,
            } => {
                if let Some(extra) = &mut self.fused_commands {
                    let index = |id| {
                        self.store
                            .scalar_int(VarRef::new(VarSpace::At, id))
                            .and_then(|n| usize::try_from(n).ok())
                    };
                    if let (Some(from), Some(to)) = (index(src_row), index(dst_row)) {
                        let space = if strings {
                            VarSpace::Dollar
                        } else {
                            VarSpace::At
                        };
                        if st.loops.len() < NEST_LIMIT
                            && self.store.transfer_row(
                                VarRef::new(space, src),
                                from,
                                VarRef::new(space, dst),
                                to,
                                count as usize,
                            )
                        {
                            for opcode in [assign, end] {
                                self.command_hits.add(opcode, count as u64);
                            }
                            *extra += count as usize * 2;
                            st.pc = pc + 3;
                            return Ok(Some(StepOutcome::Continue));
                        }
                    }
                }
                enter_loop(st, pc, pc + 2, i64::from(count))
            }
            Plan::RowCopy(index) => {
                let table = self.compiled[script_id as usize]
                    .as_ref()
                    .expect("compiled loop");
                let row = &table.row_copies[index as usize];
                if let Some(extra) = &mut self.fused_commands {
                    if st.loops.len() < NEST_LIMIT && row.apply(&mut self.store) {
                        let body = &table.ops[pc as usize + 1..=row.end_pc as usize];
                        for op in body {
                            self.command_hits.add(op.opcode, row.count as u64);
                        }
                        *extra += body.len() * row.count as usize;
                        st.pc = row.end_pc + 1;
                        return Ok(Some(StepOutcome::Continue));
                    }
                }
                enter_loop(st, pc, row.end_pc, i64::from(row.count))
            }
            Plan::LoopFill(idx) => {
                let plan = self.compiled[script_id as usize]
                    .as_ref()
                    .expect("script compiled")
                    .loop_fills[idx as usize];
                let Some(limit) = self.eval_expr_ref(st, script_id, plan.limit) else {
                    return Ok(None);
                };
                if self.fused_commands.is_none() {
                    return enter_loop(st, pc, pc + 2, limit);
                }
                if st.loops.len() >= NEST_LIMIT || limit < 0 {
                    return Ok(None);
                }
                if limit == 0 {
                    self.command_hits.add(plan.loopend_opcode, 1);
                    st.pc = pc + 3;
                    return Ok(Some(StepOutcome::Continue));
                }
                let Some(first) = 1i64.checked_add(i64::from(plan.lc_offset)) else {
                    return Ok(None);
                };
                let (Ok(start), Ok(count)) = (usize::try_from(first), usize::try_from(limit))
                else {
                    return Ok(None);
                };
                let ok = match (plan.row, plan.value) {
                    (None, LoopFillValue::Int(v)) => {
                        self.store.fill_1d_int(plan.var, start, count, v)
                    }
                    (None, LoopFillValue::Str(span)) => {
                        let table = self.compiled[script_id as usize]
                            .as_ref()
                            .expect("script compiled");
                        self.store
                            .fill_1d_str(plan.var, start, count, table.str_bytes(span))
                    }
                    (Some(row_expr), LoopFillValue::Int(v)) => {
                        let Some(row) = self.eval_expr_ref(st, script_id, row_expr) else {
                            return Ok(None);
                        };
                        let Ok(row) = usize::try_from(row) else {
                            return Ok(None);
                        };
                        self.store.fill_2d_row_int(plan.var, row, start, count, v)
                    }
                    (Some(row_expr), LoopFillValue::Str(span)) => {
                        let Some(row) = self.eval_expr_ref(st, script_id, row_expr) else {
                            return Ok(None);
                        };
                        let Ok(row) = usize::try_from(row) else {
                            return Ok(None);
                        };
                        let table = self.compiled[script_id as usize]
                            .as_ref()
                            .expect("script compiled");
                        self.store.fill_2d_row_str(
                            plan.var,
                            row,
                            start,
                            count,
                            table.str_bytes(span),
                        )
                    }
                };
                if !ok {
                    return Ok(None);
                }
                self.command_hits.add(plan.let_opcode, count as u64);
                self.command_hits.add(plan.loopend_opcode, count as u64);
                st.pc = pc + 3;
                Ok(Some(StepOutcome::Continue))
            }
            Plan::LetArray {
                var,
                dims,
                op: compound_op,
                code_len,
                code_start,
            } => {
                let mut stack = [0i64; EVAL_STACK_CAP];
                let Some(sp) =
                    self.eval_expr_stack(st, script_id, code_start, code_len, &mut stack)
                else {
                    return Ok(None);
                };
                let d = usize::from(dims);
                if sp != d + 1 {
                    return Ok(None);
                }
                if !self
                    .store
                    .write_array_int_op(var, &stack[..d], compound_op, stack[d])
                {
                    return Ok(None);
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::LetStrLit { var, span } => {
                let Some(table) = self
                    .compiled
                    .get(script_id as usize)
                    .and_then(Option::as_ref)
                else {
                    return Ok(None);
                };
                let bytes = table.str_bytes(span);
                if !self.store.write_scalar_str(var, bytes) {
                    return Ok(None);
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::LetStrVar { dst, src } => {
                if !self.store.copy_scalar_str(dst, src) {
                    return Ok(None);
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::LetStrParts { var, start, len } => {
                let mut scratch = std::mem::take(&mut self.str_scratch);
                let ok = self.eval_str_parts_into(st, script_id, start, len, &mut scratch)
                    && self.store.write_scalar_str(var, &scratch);
                self.str_scratch = scratch;
                if !ok {
                    return Ok(None);
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::DeclareFloat { var, pool_idx } => {
                let bits = self.compiled[script_id as usize]
                    .as_ref()
                    .expect("script compiled")
                    .ints[pool_idx as usize] as u64;
                self.store.reset_scalar_float(var, f64::from_bits(bits));
                Ok(Some(StepOutcome::Continue))
            }
            Plan::DeclareStrLit { var, span } => {
                let Some(table) = self
                    .compiled
                    .get(script_id as usize)
                    .and_then(Option::as_ref)
                else {
                    return Ok(None);
                };
                let bytes = table.str_bytes(span);
                self.store.reset_scalar_str(var, bytes);
                Ok(Some(StepOutcome::Continue))
            }
            Plan::DeclareStrVar { dst, src } => {
                if !self.store.reset_scalar_str_from(dst, src) {
                    return Ok(None);
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::DeclareStrParts { var, start, len } => {
                let mut scratch = std::mem::take(&mut self.str_scratch);
                let ok = self.eval_str_parts_into(st, script_id, start, len, &mut scratch);
                if ok {
                    self.store.reset_scalar_str(var, &scratch);
                }
                self.str_scratch = scratch;
                if !ok {
                    return Ok(None);
                }
                Ok(Some(StepOutcome::Continue))
            }
            Plan::Cg {
                id_start,
                id_len,
                idno_start,
                idno_len,
                args_start,
                args_len,
                file_slot,
            } => {
                if self.apply_compiled_cg(
                    st, script_id, pc, id_start, id_len, idno_start, idno_len, args_start,
                    args_len, file_slot,
                ) {
                    Ok(Some(StepOutcome::Continue))
                } else {
                    Ok(None)
                }
            }
            Plan::CgAct(index) => {
                if self.apply_compiled_cgact(st, script_id, pc, index) {
                    Ok(Some(StepOutcome::Continue))
                } else {
                    Ok(None)
                }
            }
            Plan::Go(label) => {
                let (frame_if_depth, frame_loop_depth) = st
                    .frames
                    .last()
                    .map(|f| (f.if_depth, f.loop_depth))
                    .unwrap_or((0, 0));
                let if_depth = usize::from(label.base_a) + frame_if_depth;
                let loop_depth = usize::from(label.base_b) + frame_loop_depth;
                if if_depth >= NEST_LIMIT {
                    return Err(crate::task::nesting_error("GO", if_depth, NEST_LIMIT).into());
                }
                if loop_depth >= NEST_LIMIT {
                    return Err(crate::task::nesting_error("GO", loop_depth, NEST_LIMIT).into());
                }
                if if_depth < st.if_stack.len() {
                    st.if_stack.truncate(if_depth);
                }
                if loop_depth < st.loops.len() {
                    st.loops.truncate(loop_depth);
                }
                self.fast_jump(st, label.script_id, label.pc, if_depth as u8)?;
                Ok(Some(StepOutcome::Continue))
            }
            Plan::Gosub(call_idx) => {
                if self.other.is_some() || sp_trace() {
                    return Ok(None);
                }
                let plan = self.compiled[script_id as usize]
                    .as_ref()
                    .expect("script compiled")
                    .calls[call_idx as usize];
                let mut frame = st.alloc_frame(st.script_id, st.pc, st.base_a);
                if plan.args_len > 0 {
                    let start = plan.args_start as usize;
                    let end = start + usize::from(plan.args_len);
                    for i in start..end {
                        let arg = self.compiled[script_id as usize]
                            .as_ref()
                            .expect("script compiled")
                            .call_args[i];
                        let Some(value) = self.eval_call_arg_value(st, script_id, arg) else {
                            st.recycle_frame(frame);
                            return Ok(None);
                        };
                        frame.set_arg(usize::from(arg.idx), value);
                    }
                }
                if st.frames.len() > GOSUB_MAX_CALLS {
                    st.recycle_frame(frame);
                    return Err(crate::task::nesting_error(
                        "GOSUB",
                        st.frames.len() - 1,
                        GOSUB_MAX_CALLS,
                    )
                    .into());
                }
                frame.if_depth = st.if_stack.len();
                frame.loop_depth = st.loops.len();
                st.frames.push(frame);
                let base_a = st.base_a;
                self.fast_jump(st, plan.target.script_id, plan.target.pc, base_a)?;
                Ok(Some(StepOutcome::Continue))
            }
            Plan::Return {
                rets_start,
                rets_len,
            } => {
                if self.other.is_some() {
                    return Ok(None);
                }
                if st.frames.len() <= 1 {
                    return Ok(Some(StepOutcome::Finish));
                }
                if rets_len == 0 {
                    let frame = st.frames.pop().expect("frame count > 1");
                    let return_script = frame.return_script;
                    let return_pc = frame.return_pc;
                    let base_a = frame.base_a;
                    st.if_stack.truncate(frame.if_depth);
                    st.loops.truncate(frame.loop_depth);
                    st.clear_caller_ret();
                    st.recycle_frame(frame);
                    self.fast_jump(st, return_script, return_pc, base_a)?;
                    return Ok(Some(StepOutcome::Continue));
                }
                let mut rets = std::mem::take(&mut self.call_ret_scratch);
                rets.clear();
                let start = rets_start as usize;
                let end = start + usize::from(rets_len);
                let mut ok = true;
                for i in start..end {
                    let arg = self.compiled[script_id as usize]
                        .as_ref()
                        .expect("script compiled")
                        .call_args[i];
                    let Some(value) = self.eval_call_arg_value(st, script_id, arg) else {
                        ok = false;
                        break;
                    };
                    rets.push((arg.idx, value));
                }
                if !ok {
                    for (_, value) in rets.drain(..) {
                        if let Value::Str(buf) = value {
                            st.recycle_str_buf(buf);
                        }
                    }
                    self.call_ret_scratch = rets;
                    return Ok(None);
                }
                let frame = st.frames.pop().expect("frame count > 1");
                let return_script = frame.return_script;
                let return_pc = frame.return_pc;
                let base_a = frame.base_a;
                st.if_stack.truncate(frame.if_depth);
                st.loops.truncate(frame.loop_depth);
                st.clear_caller_ret();
                if let Some(caller) = st.frames.last_mut() {
                    for (idx, value) in rets.drain(..) {
                        caller.set_ret(usize::from(idx), value);
                    }
                } else {
                    rets.clear();
                }
                self.call_ret_scratch = rets;
                st.recycle_frame(frame);
                self.fast_jump(st, return_script, return_pc, base_a)?;
                Ok(Some(StepOutcome::Continue))
            }
            Plan::Shift { var, pos, push } => {
                if self.fused_commands.is_none() {
                    return Ok(None);
                }
                let Some(index) = self.store.scalar_int(VarRef::new(VarSpace::At, pos)) else {
                    return Ok(None);
                };
                self.varact_calls = self.varact_calls.saturating_add(1);
                self.store.shift_1d(var, index.max(0) as usize, push)?;
                Ok(Some(StepOutcome::Continue))
            }
            Plan::VarInfo(index) => {
                if self.apply_compiled_varinfo(st, script_id, index) {
                    Ok(Some(StepOutcome::Continue))
                } else {
                    Ok(None)
                }
            }
            _ => unreachable!("handled by run_op"),
        }
    }
}

fn enter_loop(
    st: &mut ExecState,
    pc: u32,
    end_pc: u32,
    limit: i64,
) -> Result<Option<StepOutcome>, VmError> {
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

struct NumberedLayers {
    limit: ExprRef,
    prefix: u16,
    names: VarRef,
    suffix: Vec<u8>,
    slot: u8,
}

fn numbered_layers(ops: &[Op], builder: &ScriptBuilder, pc: usize) -> Option<NumberedLayers> {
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
    let [StrPart::Lit(prefix), StrPart::Arr1(names, index), StrPart::Int(ExprRef::Const(tail))] =
        builder.str_parts[start..start + 3]
    else {
        return None;
    };
    let counter = |expr| matches!(expr,ExprRef::Code {start,len:1} if matches!(builder.exprs[start as usize],ExprOp::LoadLc));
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
struct RowCopy {
    column: VarRef,
    src: VarRef,
    dst: VarRef,
    arrays: Box<[VarRef]>,
    start: usize,
    count: i32,
    end_pc: u32,
}

impl RowCopy {
    fn apply(&self, store: &mut crate::value::VariableStore) -> bool {
        let (Some(src), Some(dst)) = (store.scalar_int(self.src), store.scalar_int(self.dst))
        else {
            return false;
        };
        let (Ok(src), Ok(dst)) = (usize::try_from(src), usize::try_from(dst)) else {
            return false;
        };
        store.copy_int_rows(
            &self.arrays,
            src,
            dst,
            self.column,
            self.start,
            self.count as usize,
        )
    }
}

fn row_copy_plan(ops: &[Op], exprs: &[ExprOp], pc: usize) -> Option<RowCopy> {
    use ExprOp::*;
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
        let [LoadVar(dst), LoadVar(a), LoadVar(src), LoadVar(b), LoadArr2(array)] =
            &exprs[i..i + 5]
        else {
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

fn fuse_if_end_ops(ops: &mut [Op]) {
    for pc in 0..ops.len() {
        let Plan::If {
            else_pc: 0, end_pc, ..
        } = ops[pc].plan
        else {
            continue;
        };
        if end_pc as usize <= pc {
            continue;
        }
        if let Some(&Op {
            plan: Plan::IfEnd,
            opcode,
        }) = ops.get(end_pc as usize)
        {
            if let Plan::If {
                fused_end_opcode, ..
            } = &mut ops[pc].plan
            {
                *fused_end_opcode = opcode;
            }
        }
    }
}

#[inline]
fn skip_fused_if_end(
    st: &mut ExecState,
    command_hits: &mut super::CommandHits,
    extra: &mut Option<usize>,
    end_pc: u32,
    fused_end_opcode: u8,
) -> bool {
    if fused_end_opcode == 0 {
        return false;
    }
    let Some(extra) = extra else { return false };
    if st.pc != end_pc {
        if st.if_stack.len() >= NEST_LIMIT {
            return false;
        }
        *extra += 1;
        st.base_a = st.if_stack.len() as u8;
    }
    st.pc = end_pc + 1;
    command_hits.add(fused_end_opcode, 1);
    true
}

#[inline]
fn push_i64_decimal(buf: &mut Vec<u8>, value: i64) {
    if value == 0 {
        buf.push(b'0');
        return;
    }
    let mut tmp = [0u8; 24];
    let mut pos = tmp.len();
    let neg = value < 0;
    let mut n = value.unsigned_abs();
    while n > 0 {
        pos -= 1;
        tmp[pos] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    if neg {
        pos -= 1;
        tmp[pos] = b'-';
    }
    buf.extend_from_slice(&tmp[pos..]);
}

#[inline]
fn var_of_instr(ins: &RawInstr) -> Option<VarRef> {
    if ins.payload.len() != 3 {
        return None;
    }
    Some(VarRef {
        space: VarSpace::from_prefix(ins.payload[0]),
        id: u16::from_le_bytes([ins.payload[1], ins.payload[2]]),
    })
}

#[inline]
fn int_binary(op: u8, lhs: i64, rhs: i64) -> i64 {
    match op {
        0x21 => i64::from(lhs != rhs),
        0x25 => {
            if rhs == 0 {
                0
            } else {
                lhs.wrapping_rem(rhs)
            }
        }
        0x26 => i64::from(lhs != 0 && rhs != 0),
        0x2a => lhs.wrapping_mul(rhs),
        0x2b => lhs.wrapping_add(rhs),
        0x2d => lhs.wrapping_sub(rhs),
        0x2f => {
            if rhs == 0 {
                0
            } else {
                lhs.wrapping_div(rhs)
            }
        }
        0x3c => i64::from(lhs < rhs),
        0x3d => i64::from(lhs == rhs),
        0x3e => i64::from(lhs > rhs),
        0x41 => lhs & rhs,
        0x4f => lhs | rhs,
        0x53 => i64::from(lhs <= rhs),
        0x5a => i64::from(lhs >= rhs),
        0x5e => lhs ^ rhs,
        0x7c => i64::from(lhs != 0 || rhs != 0),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_i64_decimal_matches_std() {
        for &v in &[0i64, 1, -1, 42, -9999, i64::MAX, i64::MIN] {
            let mut buf = Vec::new();
            push_i64_decimal(&mut buf, v);
            assert_eq!(buf, v.to_string().into_bytes());
        }
    }

    #[test]
    fn int_binary_matches_expr_binary() {
        let ops = [
            0x21u8, 0x25, 0x26, 0x2a, 0x2b, 0x2d, 0x2f, 0x3c, 0x3d, 0x3e, 0x41, 0x4f, 0x53, 0x5a,
            0x5e, 0x7c,
        ];
        let vals = [-7i64, -1, 0, 1, 2, 13];
        for &op in &ops {
            for &a in &vals {
                for &b in &vals {
                    let expected =
                        match crate::expr::binary(op, &Value::Int(a), &Value::Int(b)).unwrap() {
                            Value::Int(v) => v,
                            other => panic!("expected int, got {other:?}"),
                        };
                    assert_eq!(int_binary(op, a, b), expected, "op={op:#x} a={a} b={b}");
                }
            }
        }
    }

    #[test]
    fn loop_limit_below_minus_one_runs_once_like_the_0474_loopend() {
        let evidence =
            include_str!("../../../../../reverse/evidence/flow_command_vectors.flat.tsv");
        let field = |path: &str| {
            evidence
                .lines()
                .find_map(|line| {
                    line.strip_prefix(path)
                        .and_then(|rest| rest.strip_prefix('\t'))
                })
                .unwrap_or_else(|| panic!("missing {path}"))
        };
        assert_eq!(field("loop_-2.limit"), "-2");
        assert_eq!(field("loop_-2.counter"), "1");
        assert_eq!(field("loop_-2.pc"), "256");
        assert_eq!(field("loop_0.limit"), "0");
        for limit in [-2, -3, i64::MIN] {
            let mut st = ExecState::new(0, 0);
            enter_loop(&mut st, 0, 9, limit).unwrap();
            assert_eq!((st.loops[0].limit, st.loops[0].counter), (1, 1));
        }
        for (limit, counter, expected) in [
            (-1, i64::MAX, true),
            (3, 3, true),
            (3, 4, false),
            (0, 1, false),
            (1, 1, true),
            (1, 2, false),
            (-2, 1, false),
        ] {
            assert_eq!(
                crate::vm::loop_continues(limit, counter),
                expected,
                "limit {limit} counter {counter}"
            );
        }
        let mut st = ExecState::new(0, 0);
        enter_loop(&mut st, 0, 9, -1).unwrap();
        assert_eq!(st.loops[0].limit, -1);
        enter_loop(&mut st, 0, 9, 0).unwrap();
        assert_eq!((st.loops[1].limit, st.pc), (0, 9));
    }

    #[test]
    fn row_copy_requires_matching_columns_and_validates_all_arrays_before_writing() {
        use ExprOp::*;
        let [index, dst, src, a, b] =
            [1300, 1301, 1302, 1303, 1304].map(|id| VarRef::new(VarSpace::At, id));
        let mut exprs = vec![LoadLc, ConstI32(1), Bin(0x2d)];
        let mut ops = vec![
            Op {
                opcode: 1,
                plan: Plan::Loop {
                    limit: ExprRef::Const(8),
                    end_pc: 4,
                },
            },
            Op {
                opcode: 2,
                plan: Plan::LetScalar {
                    var: index,
                    op: 0,
                    value: ExprRef::Code { start: 0, len: 3 },
                },
            },
        ];
        for var in [a, b] {
            ops.push(Op {
                opcode: 2,
                plan: Plan::LetArray {
                    var,
                    dims: 2,
                    op: 0,
                    code_start: exprs.len() as u32,
                    code_len: 5,
                },
            });
            exprs.extend([
                LoadVar(dst),
                LoadVar(index),
                LoadVar(src),
                LoadVar(index),
                LoadArr2(var),
            ]);
        }
        ops.push(Op {
            opcode: 3,
            plan: Plan::LoopEnd,
        });
        let mut store = crate::value::VariableStore::new();
        for (var, val) in [(index, -1), (src, 0), (dst, 1)] {
            store.declare(var, ElemType::Int, &[], &Value::Int(val));
        }
        store.declare(a, ElemType::Int, &[2, 8], &Value::Int(0));
        store.fill_2d_row_int(a, 0, 0, 8, 42);
        let plan = row_copy_plan(&ops, &exprs, 0).unwrap();
        assert!(!plan.apply(&mut store));
        assert_eq!(store.array_int_2d(a, 1, 0), Some(0));
        assert_eq!(store.scalar_int(index), Some(-1));
        store.declare(b, ElemType::Int, &[2, 8], &Value::Int(0));
        let before = store.generation();
        assert!(plan.apply(&mut store));
        assert_eq!(store.generation() - before, 24);
        assert_eq!(store.array_int_2d(a, 1, 7), Some(42));
        assert_eq!(store.scalar_int(index), Some(7));
        exprs[6] = LoadVar(dst);
        assert!(row_copy_plan(&ops, &exprs, 0).is_none());
    }

    #[test]
    fn if_end_fusion_requires_direct_no_else_exit() {
        let if_op = |else_pc, end_pc| Op {
            opcode: 10,
            plan: Plan::If {
                cond: ExprRef::Const(0),
                else_pc,
                end_pc,
                fused_end_opcode: 0,
            },
        };
        let if_end = Op {
            opcode: 11,
            plan: Plan::IfEnd,
        };
        let mut eligible = vec![if_op(0, 1), if_end];
        fuse_if_end_ops(&mut eligible);
        assert!(matches!(
            eligible[0].plan,
            Plan::If {
                fused_end_opcode: 11,
                ..
            }
        ));

        let mut nonempty = vec![if_op(0, 2), Op::GENERIC, if_end];
        fuse_if_end_ops(&mut nonempty);
        assert!(matches!(
            nonempty[0].plan,
            Plan::If {
                fused_end_opcode: 11,
                ..
            }
        ));

        let mut with_else = vec![if_op(2, 1), if_end];
        fuse_if_end_ops(&mut with_else);
        assert!(matches!(
            with_else[0].plan,
            Plan::If {
                fused_end_opcode: 0,
                ..
            }
        ));

        let mut wrong_target = vec![if_op(0, 2), if_end, Op::GENERIC];
        fuse_if_end_ops(&mut wrong_target);
        assert!(matches!(
            wrong_target[0].plan,
            Plan::If {
                fused_end_opcode: 0,
                ..
            }
        ));

        let mut wrong_next = vec![if_op(0, 1), Op::GENERIC];
        fuse_if_end_ops(&mut wrong_next);
        assert!(matches!(
            wrong_next[0].plan,
            Plan::If {
                fused_end_opcode: 0,
                ..
            }
        ));
    }

    #[test]
    fn fused_false_if_skips_stack_work_and_accounts_for_if_end() {
        let mut st = ExecState::new(0, 0);
        st.pc = 1;
        st.base_a = 1;
        st.if_stack.push(IfFrame {
            entry_pc: 0,
            end_pc: 20,
            base_a: 0,
            loop_depth: 0,
        });
        let mut hits = super::super::CommandHits::new(12);

        assert!(!skip_fused_if_end(&mut st, &mut hits, &mut None, 1, 11));
        assert!(!skip_fused_if_end(&mut st, &mut hits, &mut None, 7, 11));
        assert_eq!((st.pc, hits.by_opcode[11]), (1, 0));
        let mut extra = Some(0);
        assert!(skip_fused_if_end(&mut st, &mut hits, &mut extra, 7, 11));
        assert_eq!(extra, Some(1));
        assert_eq!(st.pc, 8);
        assert_eq!(st.base_a, 1);
        assert_eq!(st.if_stack.len(), 1);
        assert_eq!(hits.by_opcode[11], 1);

        assert_eq!(hits.total, 1);
        let before = st.pc;
        assert!(!skip_fused_if_end(&mut st, &mut hits, &mut extra, 7, 0));
        assert_eq!(st.pc, before);
        assert_eq!(hits.by_opcode[11], 1);
        assert!(skip_fused_if_end(
            &mut st, &mut hits, &mut extra, before, 11
        ));
        assert_eq!((hits.total, hits.by_opcode[11], extra), (2, 2, Some(1)));
    }

    #[test]
    fn lowered_expressions_preserve_bounds_and_argument_types() {
        use ExprOp::*;
        let mut store = crate::value::VariableStore::new();
        let mut st = ExecState::new(0, 0);
        let [idx, x, lo, hi] = [1400, 1401, 1402, 1403].map(|id| VarRef::new(VarSpace::At, id));
        store.reset_scalar_int(idx, 1);
        store.reset_scalar_int(x, 9);
        store.declare(lo, ElemType::Int, &[2], &Value::Int(5));
        store.declare(hi, ElemType::Int, &[2], &Value::Int(9));
        let range = [
            LoadVar(idx),
            LoadArr1(lo),
            LoadVar(x),
            Bin(0x53),
            LoadVar(idx),
            LoadArr1(hi),
            LoadVar(x),
            Bin(0x5a),
            Bin(0x26),
        ];
        let check = DirectExpr::lower(&range).unwrap();
        assert_eq!(check.eval(&store, &st), Some(1));
        store.reset_scalar_int(x, 10);
        assert_eq!(check.eval(&store, &st), Some(0));
        store.reset_scalar_int(idx, -1);
        assert_eq!(check.eval(&store, &st), None);
        let arg = DirectExpr::lower(&[ConstI32(1), LoadPint]).unwrap();
        assert_eq!(arg.eval(&store, &st), Some(0));
        st.frames[0].args[0] = Some(Value::Int(42));
        assert_eq!(arg.eval(&store, &st), Some(42));
        st.frames[0].args[0] = Some(Value::Float(42.0));
        assert_eq!(arg.eval(&store, &st), None);
        assert!(DirectExpr::lower(&[ConstI32(17), LoadPint]).is_none());
        assert!(DirectExpr::lower(&[LoadVar(x), LoadSys(1), Bin(0x2b)]).is_none());
    }

    #[test]
    fn direct_filters_check_both_operands_and_match_indices() {
        use ExprOp::*;
        let [i, tags, values, a, b] =
            [1400, 1401, 1402, 1403, 1404].map(|id| VarRef::new(VarSpace::At, id));
        let mut store = crate::value::VariableStore::new();
        let st = ExecState::new(0, 0);
        let mut code = [
            LoadVar(i),
            LoadArr1(tags),
            ConstI32(3),
            Bin(0x3d),
            LoadVar(i),
            LoadArr1(values),
            LoadVar(a),
            Bin(0x3d),
            LoadVar(i),
            LoadArr1(values),
            LoadVar(b),
            Bin(0x3d),
            Bin(0x7c),
            Bin(0x26),
        ];
        let filter = DirectExpr::lower(&code).unwrap();
        store.reset_scalar_int(i, 0);
        store.reset_scalar_int(a, 1);
        store.declare(tags, ElemType::Int, &[1], &Value::Int(3));
        store.declare(values, ElemType::Int, &[1], &Value::Int(1));
        assert_eq!(filter.eval(&store, &st), None);
        store.reset_scalar_int(b, 2);
        assert_eq!(filter.eval(&store, &st), Some(1));
        store.reset_scalar_int(a, 3);
        assert_eq!(filter.eval(&store, &st), Some(0));
        code[8] = LoadLc;
        assert!(DirectExpr::lower(&code).is_none());
    }

    #[test]
    fn numbered_layers_require_matching_counters_and_only_one_write() {
        let mut builder = ScriptBuilder::new();
        let array = VarRef::new(VarSpace::Dollar, 1200);
        let lc = ExprRef::Code { start: 0, len: 1 };
        builder.exprs.push(ExprOp::LoadLc);
        builder.str_parts.extend([
            StrPart::Lit(0),
            StrPart::Arr1(array, lc),
            StrPart::Int(ExprRef::Const(1)),
        ]);
        builder.cg_args.push(CgArg {
            slot: 39,
            comp: 0,
            expr: CallArgExpr::Int(lc),
        });
        let mut ops = [
            Op {
                opcode: 1,
                plan: Plan::Loop {
                    limit: ExprRef::Const(2),
                    end_pc: 2,
                },
            },
            Op {
                opcode: 2,
                plan: Plan::Cg {
                    id_start: 0,
                    id_len: 3,
                    idno_start: 0,
                    idno_len: 0,
                    args_start: 0,
                    args_len: 1,
                    file_slot: u8::MAX,
                },
            },
            Op {
                opcode: 3,
                plan: Plan::LoopEnd,
            },
        ];
        assert!(numbered_layers(&ops, &builder, 0).is_some());
        builder.cg_args[0].comp = 1;
        assert!(numbered_layers(&ops, &builder, 0).is_none());
        builder.cg_args[0].comp = 0;
        builder.exprs[0] = ExprOp::LoadMouseX;
        assert!(numbered_layers(&ops, &builder, 0).is_none());
        builder.exprs[0] = ExprOp::LoadLc;
        ops[2] = Op::GENERIC;
        assert!(numbered_layers(&ops, &builder, 0).is_none());
    }

    #[test]
    fn bytecode_types_stay_compact() {
        assert!(std::mem::size_of::<ExprOp>() <= 8);
        assert!(std::mem::size_of::<ExprRef>() <= 8);
        assert!(std::mem::size_of::<Op>() <= 24);
    }
}
