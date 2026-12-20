use yu_diag::Boundary;

use crate::code;
use crate::diag;
use crate::value::Value;
use crate::value::var_ref::ElemType;

pub(super) fn format_float(v: f64) -> String {
    if v.is_nan() {
        "nan".to_string()
    } else if v.is_infinite() {
        if v > 0.0 { "inf".to_string() } else { "-inf".to_string() }
    } else if v == v.trunc() && v.abs() < 1e15 {
        format!("{v:.1}")
    } else {
        format!("{v:?}")
    }
}

pub(super) fn type_mix(op: &str, a: &Value, b: &Value) -> yu_diag::Diag {
    fn show(value: &Value) -> String {
        match value {
            Value::Int(v) => v.to_string(),
            Value::Float(v) => format!("{v:?}"),
            Value::Str(bytes) => {
                let head = &bytes[..bytes.len().min(32)];
                let text: String = head
                    .iter()
                    .map(|&b| if (0x20..0x7f).contains(&b) { b as char } else { '.' })
                    .collect();
                format!("STR(len={} \"{}\")", bytes.len(), text)
            }
        }
    }
    diag::unimplemented(
        code::rt::VAR_TYPE,
        Boundary::Script,
        format!(
            "{op} operand types are unsupported: {} {op} {} (engine load-time conversion details not evidenced; DIV-RT-002)",
            show(a),
            show(b)
        ),
    )
}

#[derive(Clone, Debug, PartialEq)]
pub enum SlotData {
    ScalarInt(i64),
    Int(Vec<i64>),
    Float(Vec<f64>),
    Str(Vec<Vec<u8>>),
}

#[derive(Clone, Copy, Debug)]
pub(super) enum ShiftEnd {
    Uninitialized,
    Full,
    End(usize),
}

#[inline]
pub(super) fn coerce_int(v: &Value) -> i64 {
    match v {
        Value::Int(i) => *i,
        Value::Float(f) => trunc_f64_to_i64(*f),
        Value::Str(s) => String::from_utf8_lossy(s).trim().parse::<i64>().unwrap_or(0),
    }
}

#[inline]
pub(super) fn coerce_float(v: &Value) -> f64 {
    match v {
        Value::Int(i) => *i as f64,
        Value::Float(f) => *f,
        Value::Str(s) => String::from_utf8_lossy(s).trim().parse::<f64>().unwrap_or(0.0),
    }
}

#[inline]
pub(super) fn assign_str_slot(slot: &mut Vec<u8>, value: &Value) {
    match value {
        Value::Str(s) => {
            slot.clear();
            slot.extend_from_slice(s);
        }
        Value::Int(i) => {
            slot.clear();
            push_i64_bytes(slot, *i);
        }
        Value::Float(f) => {
            slot.clear();
            let mut buf = [0u8; 64];
            let text = format_float_buf(*f, &mut buf);
            slot.extend_from_slice(text);
        }
    }
}

pub(super) fn coerce_str(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    assign_str_slot(&mut out, v);
    out
}

pub(super) fn coerce_str_owned(v: Value) -> Vec<u8> {
    match v {
        Value::Str(s) => s,
        Value::Int(i) => i.to_string().into_bytes(),
        Value::Float(f) => format!("{f:.6}").into_bytes(),
    }
}

pub fn trunc_f64_to_i64(f: f64) -> i64 {
    const TWO63: f64 = 9_223_372_036_854_775_808.0;
    if f.is_finite() && (-TWO63..TWO63).contains(&f) {
        f as i64
    } else {
        i64::MIN
    }
}

pub(super) fn coerce_to(ty: ElemType, v: &Value) -> Value {
    match (ty, v) {
        (ElemType::Int, Value::Int(i)) => Value::Int(*i),
        (ElemType::Int, Value::Float(f)) => Value::Int(trunc_f64_to_i64(*f)),
        (ElemType::Int, Value::Str(s)) => {
            let t = String::from_utf8_lossy(s);
            Value::Int(t.trim().parse::<i64>().unwrap_or(0))
        }
        (ElemType::Float, Value::Int(i)) => Value::Float(*i as f64),
        (ElemType::Float, Value::Float(f)) => Value::Float(*f),
        (ElemType::Float, Value::Str(s)) => {
            let t = String::from_utf8_lossy(s);
            Value::Float(t.trim().parse::<f64>().unwrap_or(0.0))
        }
        (ElemType::Str, Value::Str(s)) => Value::Str(s.clone()),
        (ElemType::Str, Value::Int(i)) => Value::Str(i.to_string().into_bytes()),
        (ElemType::Str, Value::Float(f)) => Value::Str(format!("{f:.6}").into_bytes()),
    }
}

fn push_i64_bytes(out: &mut Vec<u8>, value: i64) {
    let mut digits = [0u8; 20];
    let mut cur = value.unsigned_abs();
    let mut n = 0;
    loop {
        digits[n] = b'0' + (cur % 10) as u8;
        cur /= 10;
        n += 1;
        if cur == 0 {
            break;
        }
    }
    if value < 0 {
        out.push(b'-');
    }
    for &d in digits[..n].iter().rev() {
        out.push(d);
    }
}

struct BufWriter<'a> {
    buf: &'a mut [u8],
    len: usize,
}

impl core::fmt::Write for BufWriter<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let bytes = s.as_bytes();
        if self.len + bytes.len() > self.buf.len() {
            return Err(core::fmt::Error);
        }
        self.buf[self.len..self.len + bytes.len()].copy_from_slice(bytes);
        self.len += bytes.len();
        Ok(())
    }
}

fn format_float_buf(value: f64, buf: &mut [u8; 64]) -> &[u8] {
    let len = {
        let mut w = BufWriter {
            buf: buf.as_mut_slice(),
            len: 0,
        };
        let _ = core::fmt::write(&mut w, format_args!("{value:.6}"));
        w.len
    };
    &buf[..len]
}
