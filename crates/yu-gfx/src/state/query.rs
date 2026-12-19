mod cginfo;
mod compound_cg_value;
mod fontinfo;
mod info;
mod windowinfo;

use std::collections::BTreeMap;
use std::collections::BTreeSet;

pub use compound_cg_value::compound_cg_value;
use yu_diag::Diag;
use yu_model::value::Value;

use crate::error;
use crate::frame::Viewport;
use crate::layer::EngineValue;
use crate::layer::LayerId;
use crate::layer::SizeU32;

pub fn viewport_to_size(v: Viewport) -> SizeU32 {
    SizeU32 {
        width: v.width,
        height: v.height,
    }
}

pub fn clamp_color(n: i64) -> u32 {
    n.clamp(0, 0x00ff_ffff) as u32
}

pub fn int_arg(v: &Value) -> Option<i64> {
    match v {
        Value::Int(i) => Some(*i),
        Value::Float(f) => Some(trunc_f64_to_i64(*f)),
        _ => None,
    }
}

pub fn trunc_f64_to_i64(f: f64) -> i64 {
    const TWO63: f64 = 9_223_372_036_854_775_808.0;
    if f.is_finite() && f < TWO63 && f >= -TWO63 {
        f as i64
    } else {
        i64::MIN
    }
}

pub(super) const CGINFO_FLAG_ORDER: &[&str] = &[
    "EXIST", "E", "A", "T", "TID", "TA", "X", "Y", "Z", "MODE", "SX", "SY", "FX", "FY", "FBX", "FBY", "FEX", "FEY",
    "FEZ", "TEX", "ONMOUSE", "ONMOUSE2", "ONMOUSE3", "COLOR", "TRIM", "LINT", "LINT2", "MFILE",
];

pub(super) fn single_flag<'a>(flags: &BTreeMap<&'a str, i64>, command: &str) -> Result<Option<(&'a str, i64)>, Diag> {
    if flags.len() > 1 {
        return Err(error::unimplemented(
            error::code::INFO_MULTI,
            format!(
                "{command} sets {} query fields at once; multi-field LET write-back order is not evidenced",
                flags.len()
            ),
        ));
    }
    Ok(flags.iter().next().map(|(k, v)| (*k, *v)))
}

pub fn flag_value(v: &Value) -> bool {
    match v {
        Value::Int(i) => *i != 0,
        Value::Float(f) => *f != 0.0,
        Value::Str(b) => !b.is_empty(),
    }
}

pub fn find_value(params: &[(std::rc::Rc<str>, EngineValue, bool)], name: &str) -> Option<EngineValue> {
    params.iter().find(|(n, _, _)| &**n == name).map(|(_, v, _)| v.clone())
}

pub fn find_int(params: &[(std::rc::Rc<str>, EngineValue, bool)], name: &str) -> Option<i64> {
    find_value(params, name).and_then(|v| v.as_int())
}

pub fn find_f64(params: &[(std::rc::Rc<str>, EngineValue, bool)], name: &str) -> Option<f64> {
    find_value(params, name).and_then(|v| v.as_f64())
}

pub fn clamp_frame(frame: i64, frames: u32) -> u32 {
    if frames == 0 {
        return 0;
    }
    let max = i64::from(frames - 1);
    frame.clamp(0, max) as u32
}

pub(super) fn display_key(key: &[u8]) -> String {
    LayerId::new(key.to_vec()).display()
}

pub fn find_str<'a>(params: &'a [(std::rc::Rc<str>, EngineValue, bool)], name: &str) -> Option<&'a [u8]> {
    params
        .iter()
        .find(|(n, _, _)| &**n == name)
        .and_then(|(_, v, _)| match v {
            EngineValue::Str(b) => Some(b.as_slice()),
            _ => None,
        })
}

pub fn flag(params: &[(std::rc::Rc<str>, EngineValue, bool)], name: &str) -> bool {
    find_value(params, name).is_some_and(|v| match v {
        EngineValue::Int(i) => i != 0,
        EngineValue::Float(f) => f != 0.0,
        EngineValue::Str(b) => !b.is_empty(),
    })
}

pub(super) fn value_truthy(v: &EngineValue) -> bool {
    match v {
        EngineValue::Int(i) => *i != 0,
        EngineValue::Float(f) => *f != 0.0,
        EngineValue::Str(b) => !b.is_empty(),
    }
}

pub fn active_params(params: &[(std::rc::Rc<str>, EngineValue, bool)]) -> BTreeSet<&str> {
    params
        .iter()
        .filter(|(_, v, _)| value_truthy(v))
        .map(|(n, _, _)| &**n)
        .collect()
}

pub(super) fn compound_int(old: i64, rhs: i64, op: u8) -> i64 {
    match op {
        3 => old.wrapping_mul(rhs),
        4 if rhs == 0 => old,
        4 => old.wrapping_div(rhs),
        _ => rhs,
    }
}

pub(super) fn compound_float(old: f64, rhs: f64, op: u8) -> f64 {
    match op {
        3 => old * rhs,
        4 if rhs == 0.0 => old,
        4 => old / rhs,
        _ => rhs,
    }
}
