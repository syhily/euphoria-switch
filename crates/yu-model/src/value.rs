mod coerce;
mod declare;
mod fill;
mod index;
mod ops;
mod read;
mod rows;
mod search;
mod store;
mod text;
mod var_ref;
mod var_slot;
mod write;

use coerce::SearchIndex;
use coerce::ShiftEnd;
pub use coerce::SlotData;
use coerce::coerce_float;
use coerce::coerce_int;
use coerce::coerce_str;
use coerce::coerce_str_owned;
use coerce::coerce_to;
use coerce::format_float;
pub use coerce::trunc_f64_to_i64;
use coerce::type_mix;
use index::array_index_bounds_error;
use index::element_count;
pub use index::linear_offset;
pub use index::linear_offset_for;
pub use index::linear_offset_prefix_for;
use store::DENSE_CAP;
pub use store::VariableStore;
use store::dense_index;
pub use store::int_compound_op;
pub use var_ref::ElemType;
pub use var_ref::VarRef;
pub use var_ref::VarSpace;
pub use var_slot::VarSlot;
use yu_diag::Boundary;

use crate::code;
use crate::diag;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Int(i64),
    Float(f64),
    Str(Vec<u8>),
}

impl Value {
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Int(_) => "INT",
            Value::Float(_) => "FLT",
            Value::Str(_) => "STR",
        }
    }

    pub fn as_int(&self) -> Option<i64> {
        match self {
            Value::Int(v) => Some(*v),
            _ => None,
        }
    }

    #[must_use]
    pub fn to_int_lossy(&self) -> i64 {
        match coerce_to(ElemType::Int, self) {
            Value::Int(v) => v,
            _ => 0,
        }
    }

    pub fn to_int_param(&self) -> Result<i64, yu_diag::Diag> {
        match self {
            Value::Int(v) => Ok(*v),
            Value::Float(v) => Ok(trunc_f64_to_i64(*v)),
            Value::Str(_) => Err(diag::fatal(
                code::rt::VAR_TYPE,
                Boundary::Script,
                format!("integer parameter received {}", self.type_name()),
            )),
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Int(v) => Some(*v as f64),
            Value::Float(v) => Some(*v),
            Value::Str(_) => None,
        }
    }

    pub fn truthy(&self) -> Result<bool, yu_diag::Diag> {
        match self {
            Value::Int(v) => Ok(*v != 0),
            Value::Float(v) => Ok(*v != 0.0),
            Value::Str(_) => Err(diag::unimplemented(
                code::rt::UNDETERMINED,
                Boundary::Script,
                "string truthiness semantics are not evidenced (the manual only defines numeric/string comparison; DIV-RT-002)",
            )),
        }
    }

    pub fn to_event_repr(&self) -> String {
        match self {
            Value::Int(v) => v.to_string(),
            Value::Float(v) => format_float(*v),
            Value::Str(bytes) => format!("{:?}", String::from_utf8_lossy(bytes)),
        }
    }
}
