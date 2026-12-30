pub mod aot;
pub mod apply;
pub mod archive;
pub mod compile;
pub mod expr;
pub mod run;
pub mod script;
mod window_plans;
mod wire;

pub use apply::Plan;
pub(super) use compile::CgActPlan;
pub(super) use compile::LoopFillPlan;
pub use expr::DirectExpr;
pub use expr::ExprOp;
pub use expr::StrPart;
pub use run::fuse_if_end_ops;
pub use run::int_binary;
pub use run::push_i64_decimal;
pub use run::skip_fused_if_end;
pub use script::CompiledScript;
pub use script::RowCopy;
pub use script::ScriptBuilder;
pub use script::enter_loop;
pub use script::numbered_layers;
pub use script::row_copy_plan;
use smallvec::SmallVec;
use yu_model::expr::ParamTy;
use yu_model::value::VarRef;

use crate::vm::frames::LabelTarget;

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
    Affine { slope: i64, intercept: i64 },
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

pub struct NumberedLayers {
    limit: ExprRef,
    prefix: u16,
    names: VarRef,
    suffix: Vec<u8>,
    slot: u8,
}
