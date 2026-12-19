mod coerce;
mod index;
mod var_ref;
pub use var_ref::ElemType;
pub use var_ref::VarRef;
pub use var_ref::VarSpace;
mod var_slot;
pub use var_slot::VarSlot;

mod declare;
mod fill;
mod read;
mod rows;
mod search;
mod text;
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

    pub fn add(&self, rhs: &Value) -> Result<Value, yu_diag::Diag> {
        match (self, rhs) {
            (Value::Str(a), Value::Str(b)) => {
                let mut v = Vec::with_capacity(a.len() + b.len());
                v.extend_from_slice(a);
                v.extend_from_slice(b);
                Ok(Value::Str(v))
            }
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a.wrapping_add(*b))),
            _ => match (self.as_f64(), rhs.as_f64()) {
                (Some(a), Some(b)) => Ok(Value::Float(a + b)),
                _ => Err(type_mix("+", self, rhs)),
            },
        }
    }

    pub fn sub(&self, rhs: &Value) -> Result<Value, yu_diag::Diag> {
        match (self, rhs) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a.wrapping_sub(*b))),
            _ => match (self.as_f64(), rhs.as_f64()) {
                (Some(a), Some(b)) => Ok(Value::Float(a - b)),
                _ => Err(type_mix("-", self, rhs)),
            },
        }
    }

    pub fn mul(&self, rhs: &Value) -> Result<Value, yu_diag::Diag> {
        match (self, rhs) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a.wrapping_mul(*b))),
            _ => match (self.as_f64(), rhs.as_f64()) {
                (Some(a), Some(b)) => Ok(Value::Float(a * b)),
                _ => Err(type_mix("*", self, rhs)),
            },
        }
    }

    pub fn div(&self, rhs: &Value) -> Result<Value, yu_diag::Diag> {
        match (self, rhs) {
            (Value::Int(_), Value::Int(0)) => Ok(Value::Int(0)),
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a.wrapping_div(*b))),
            _ => match (self.as_f64(), rhs.as_f64()) {
                (Some(a), Some(0.0)) => Ok(Value::Float(a)),
                (Some(a), Some(b)) => Ok(Value::Float(a / b)),
                _ => Err(type_mix("/", self, rhs)),
            },
        }
    }

    pub fn rem(&self, rhs: &Value) -> Result<Value, yu_diag::Diag> {
        match (self, rhs) {
            (Value::Int(_), Value::Int(0)) => Ok(Value::Int(0)),
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a.wrapping_rem(*b))),
            _ => match (self.as_f64(), rhs.as_f64()) {
                (Some(a), Some(0.0)) => Ok(Value::Float(a)),
                (Some(a), Some(b)) => Ok(Value::Float(a % b)),
                _ => Err(type_mix("%", self, rhs)),
            },
        }
    }

    pub fn eq(&self, rhs: &Value) -> Result<bool, yu_diag::Diag> {
        match (self, rhs) {
            (Value::Str(a), Value::Str(b)) => Ok(a == b),
            (Value::Int(a), Value::Int(b)) => Ok(a == b),
            (Value::Float(a), Value::Float(b)) => Ok(a == b),
            _ => match (self.as_f64(), rhs.as_f64()) {
                (Some(a), Some(b)) => Ok(a == b),
                _ => Err(type_mix("==", self, rhs)),
            },
        }
    }

    pub fn ne(&self, rhs: &Value) -> Result<bool, yu_diag::Diag> {
        Ok(!self.eq(rhs)?)
    }

    pub(super) fn ordering_number(&self) -> f64 {
        match self {
            Value::Int(v) => *v as f64,
            Value::Float(v) => *v,
            Value::Str(_) => 0.0,
        }
    }

    pub(super) fn cmp(&self, rhs: &Value) -> Result<std::cmp::Ordering, yu_diag::Diag> {
        let (a, b) = (self.ordering_number(), rhs.ordering_number());
        Ok(match a.partial_cmp(&b) {
            Some(o) => o,
            None => std::cmp::Ordering::Greater,
        })
    }

    pub fn lt(&self, rhs: &Value) -> Result<bool, yu_diag::Diag> {
        Ok(self.cmp(rhs)? == std::cmp::Ordering::Less)
    }
    pub fn le(&self, rhs: &Value) -> Result<bool, yu_diag::Diag> {
        Ok(self.cmp(rhs)? != std::cmp::Ordering::Greater)
    }
    pub fn gt(&self, rhs: &Value) -> Result<bool, yu_diag::Diag> {
        Ok(self.cmp(rhs)? == std::cmp::Ordering::Greater)
    }
    pub fn ge(&self, rhs: &Value) -> Result<bool, yu_diag::Diag> {
        Ok(self.cmp(rhs)? != std::cmp::Ordering::Less)
    }

    pub fn bitand(&self, rhs: &Value) -> Result<Value, yu_diag::Diag> {
        match (self, rhs) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a & b)),
            _ => Err(type_mix("&", self, rhs)),
        }
    }
    pub fn bitor(&self, rhs: &Value) -> Result<Value, yu_diag::Diag> {
        match (self, rhs) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a | b)),
            _ => Err(type_mix("|", self, rhs)),
        }
    }
    pub fn bitxor(&self, rhs: &Value) -> Result<Value, yu_diag::Diag> {
        match (self, rhs) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a ^ b)),
            _ => Err(type_mix("^", self, rhs)),
        }
    }

    pub fn logand(&self, rhs: &Value) -> Result<Value, yu_diag::Diag> {
        Ok(Value::Int((self.truthy()? && rhs.truthy()?) as i64))
    }
    pub fn logor(&self, rhs: &Value) -> Result<Value, yu_diag::Diag> {
        Ok(Value::Int((self.truthy()? || rhs.truthy()?) as i64))
    }

    pub fn neg(&self) -> Result<Value, yu_diag::Diag> {
        match self {
            Value::Int(v) => Ok(Value::Int(v.wrapping_neg())),
            Value::Float(v) => Ok(Value::Float(-v)),
            Value::Str(_) => Err(type_mix("unary -", self, self)),
        }
    }

    pub fn cast_to_str(&self) -> Result<Value, yu_diag::Diag> {
        Ok(match self {
            Value::Str(_) => self.clone(),
            Value::Int(v) => Value::Str(v.to_string().into_bytes()),
            Value::Float(v) => Value::Str(format!("{v:.6}").into_bytes()),
        })
    }

    pub fn cast_to_int(&self) -> Result<Value, yu_diag::Diag> {
        match self {
            Value::Int(_) => Ok(self.clone()),
            Value::Float(v) => Ok(Value::Int(trunc_f64_to_i64(*v))),
            Value::Str(bytes) => {
                let text = String::from_utf8_lossy(bytes);
                let t = text.trim();

                if t.is_empty() {
                    return Ok(Value::Int(0));
                }
                let parsed = if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                    i64::from_str_radix(hex, 16).ok()
                } else if t.contains('.') {
                    t.parse::<f64>().ok().map(trunc_f64_to_i64)
                } else {
                    t.parse::<i64>().ok()
                };
                match parsed {
                    Some(v) => Ok(Value::Int(v)),
                    None => Err(diag::unimplemented(
                        code::rt::UNDETERMINED,
                        Boundary::Script,
                        format!("string-to-number conversion failed: {t:?} (manual: β version uncertain; DIV-RT-002)"),
                    )),
                }
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct VariableStore {
    dense: [Vec<Option<VarSlot>>; 2],

    overflow: rustc_hash::FxHashMap<(VarSpace, u16), VarSlot>,

    generation: u64,

    pub partial_index: bool,
}

const DENSE_CAP: usize = u16::MAX as usize + 1;

#[inline]
pub fn int_compound_op(op: u8, cur: i64, rhs: i64) -> Option<i64> {
    Some(match op {
        0 => rhs,
        1 => cur.wrapping_add(rhs),
        2 => cur.wrapping_sub(rhs),
        3 => cur.wrapping_mul(rhs),
        4 => {
            if rhs == 0 {
                cur
            } else {
                cur.wrapping_div(rhs)
            }
        }
        5 => {
            if rhs == 0 {
                cur
            } else {
                cur.wrapping_rem(rhs)
            }
        }
        6 => cur & rhs,
        7 => cur | rhs,
        8 => cur ^ rhs,
        _ => return None,
    })
}

#[inline]
fn dense_index(space: VarSpace) -> usize {
    match space {
        VarSpace::Dollar | VarSpace::LegacyStr => 1,
        _ => 0,
    }
}

impl VariableStore {
    pub fn new() -> Self {
        Self::default()
    }
}
