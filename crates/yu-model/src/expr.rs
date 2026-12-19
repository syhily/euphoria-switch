mod evaluator;
mod instr;
mod lvalue;
mod simple;
mod stack;
pub use evaluator::Evaluator;
mod decode;
pub use decode::decode;
pub use decode::decode_pooled;
pub use decode::decode_self_delimited;
pub use decode::decode_string_literal;
pub use decode::decode_string_literal_with;
pub use instr::const_value_instrs;
pub use instr::instr_supported;
use instr::malformed;
use instr::read_i64;
pub use instr::scan_literal_term;
pub use instr::single_value_var;
pub use instr::single_var;
use instr::split_record;
use instr::var_of;
pub use instr::window_literal_unclosed;
pub use lvalue::LValuePlan;
pub use lvalue::lvalue_plan;
pub use simple::simple_expr;
pub use stack::VarAccess;
pub use stack::binary;
use stack::binary_int;
use stack::int_of;
use stack::pop_val;
use stack::underflow;
use yu_diag::Boundary;

use crate::code;
use crate::diag;
use crate::value::Value;
use crate::value::VarRef;
use crate::value::VarSpace;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawInstr {
    pub offset: usize,
    pub op: u8,

    pub payload: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Slot {
    Val(Value),
    Ref(VarRef),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamTy {
    Int,
    Float,
    Str,

    Raw,
}

impl ParamTy {
    pub fn coerce(self, v: Value) -> Value {
        match self {
            ParamTy::Int => Value::Int(
                v.as_int()
                    .unwrap_or_else(|| crate::value::trunc_f64_to_i64(v.as_f64().unwrap_or(0.0))),
            ),

            ParamTy::Float => Value::Float(v.as_f64().unwrap_or(0.0)),
            ParamTy::Str => match v {
                Value::Str(_) => v,
                other => Value::Str(other.to_event_repr().into_bytes()),
            },
            ParamTy::Raw => v,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LValue {
    pub var: VarRef,

    pub indices: smallvec::SmallVec<[i64; 4]>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IndexExpr {
    Const(i64),
    Var(VarRef),

    VarOpConst { var: VarRef, op: u8, value: i64 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SimpleExpr {
    Const(i64),
    Var(VarRef),
    VarOpConst { var: VarRef, op: u8, value: i64 },
    ConstOpVar { value: i64, op: u8, var: VarRef },
    VarOpVar { lhs: VarRef, op: u8, rhs: VarRef },
}
