use yu_diag::Boundary;

use crate::code;
use crate::diag;
use crate::value::Value;
use crate::value::coerce::trunc_f64_to_i64;
use crate::value::coerce::type_mix;

impl Value {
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

    pub(super) fn cmp(&self, rhs: &Value) -> std::cmp::Ordering {
        match self.ordering_number().partial_cmp(&rhs.ordering_number()) {
            Some(o) => o,
            None => std::cmp::Ordering::Greater,
        }
    }

    pub fn lt(&self, rhs: &Value) -> Result<bool, yu_diag::Diag> {
        Ok(self.cmp(rhs) == std::cmp::Ordering::Less)
    }
    pub fn le(&self, rhs: &Value) -> Result<bool, yu_diag::Diag> {
        Ok(self.cmp(rhs) != std::cmp::Ordering::Greater)
    }
    pub fn gt(&self, rhs: &Value) -> Result<bool, yu_diag::Diag> {
        Ok(self.cmp(rhs) == std::cmp::Ordering::Greater)
    }
    pub fn ge(&self, rhs: &Value) -> Result<bool, yu_diag::Diag> {
        Ok(self.cmp(rhs) != std::cmp::Ordering::Less)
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

    #[inline]
    pub fn cast_to_str(&self) -> Result<Value, yu_diag::Diag> {
        Ok(match self {
            Value::Str(_) => self.clone(),
            Value::Int(v) => {
                let mut bytes = Vec::with_capacity(20);
                push_i64_decimal(&mut bytes, *v);
                Value::Str(bytes)
            }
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

#[inline]
pub fn push_i64_decimal(buf: &mut Vec<u8>, value: i64) {
    const PAIRS: [[u8; 2]; 100] = {
        let mut table = [[0u8; 2]; 100];
        let mut i = 0;
        while i < 100 {
            table[i] = [b'0' + (i / 10) as u8, b'0' + (i % 10) as u8];
            i += 1;
        }
        table
    };
    if value == 0 {
        buf.push(b'0');
        return;
    }
    let mut tmp = [0u8; 20];
    let mut pos = tmp.len();
    let neg = value < 0;
    let mut n = value.unsigned_abs();
    while n >= 100 {
        let r = (n % 100) as usize;
        n /= 100;
        pos -= 2;
        tmp[pos..pos + 2].copy_from_slice(&PAIRS[r]);
    }
    if n < 10 {
        pos -= 1;
        tmp[pos] = b'0' + n as u8;
    } else {
        pos -= 2;
        tmp[pos..pos + 2].copy_from_slice(&PAIRS[n as usize]);
    }
    if neg {
        pos -= 1;
        tmp[pos] = b'-';
    }
    buf.extend_from_slice(&tmp[pos..]);
}
