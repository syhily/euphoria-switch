pub mod expr;
pub use expr::{DirectExpr, ExprOp, StrPart};
pub mod compile;
pub(super) use compile::{CgActPlan, LoopFillPlan};
pub mod apply;
pub use apply::Plan;
pub mod script;
pub use script::{
    enter_loop, numbered_layers, row_copy_plan, CompiledScript, RowCopy, ScriptBuilder,
};
pub mod run;
use run::var_of_instr;
pub use run::{fuse_if_end_ops, int_binary, push_i64_decimal, skip_fused_if_end};

pub mod aot;
pub mod archive;

use rustc_hash::FxHashMap;
use smallvec::{smallvec, SmallVec};
use yu_diag::{Boundary, Diag};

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
pub enum ExprRef {
    Direct(u32),
    Const(i32),
    Var(VarRef),
    Code { start: u32, len: u16 },
}

#[derive(Clone, Copy)]
pub enum CallArgExpr {
    Int(ExprRef),
    StrLit(u16),
    StrVar(VarRef),
    StrParts { start: u32, len: u8 },
}

#[derive(Clone, Copy)]
pub struct CallArg {
    idx: u8,
    ty: ParamTy,
    expr: CallArgExpr,
}

#[derive(Clone, Copy)]
pub struct CallPlan {
    pub target: LabelTarget,
    pub args_start: u32,
    pub args_len: u8,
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
pub struct VarInfoPlan {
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
pub struct Op {
    pub opcode: u8,
    pub plan: Plan,
}

impl Op {
    pub const GENERIC: Op = Op {
        opcode: 0,
        plan: Plan::Generic,
    };
}

#[derive(Clone, Copy)]
pub struct CgArg {
    pub slot: u8,
    pub comp: u8,
    pub expr: CallArgExpr,
}

enum StrTerm {
    Parts(SmallVec<[StrPart; 8]>),
    IntSpan(usize, usize),
    Ref(VarRef, usize),
}

const EVAL_STACK_CAP: usize = 16;

impl Vm {}

pub struct NumberedLayers {
    limit: ExprRef,
    prefix: u16,
    names: VarRef,
    suffix: Vec<u8>,
    slot: u8,
}
