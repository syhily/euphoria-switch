mod value_group;
pub use value_group::Value;
mod var_slot;
pub use var_slot::VarSlot;

mod declare;
mod read;
mod text;
mod write;

use yu_diag::Boundary;

use crate::{code, diag};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum VarSpace {
    At,

    Dollar,

    LegacyNum,

    LegacyStr,

    Other(u8),
}

impl VarSpace {
    pub const fn from_prefix(b: u8) -> Self {
        match b {
            0x40 => VarSpace::At,
            0x24 => VarSpace::Dollar,
            0x23 => VarSpace::LegacyStr,
            0x60 => VarSpace::LegacyNum,
            other => VarSpace::Other(other),
        }
    }

    pub const fn for_elem(ty: ElemType) -> Self {
        match ty {
            ElemType::Int | ElemType::Float => VarSpace::At,
            ElemType::Str => VarSpace::Dollar,
        }
    }

    pub const fn is_legacy(self) -> bool {
        matches!(self, VarSpace::LegacyNum | VarSpace::LegacyStr)
    }

    pub const fn prefix(self) -> u8 {
        match self {
            VarSpace::At => 0x40,
            VarSpace::Dollar => 0x24,
            VarSpace::LegacyStr => 0x23,
            VarSpace::LegacyNum => 0x60,
            VarSpace::Other(b) => b,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VarRef {
    pub space: VarSpace,
    pub id: u16,
}

impl VarRef {
    pub const fn new(space: VarSpace, id: u16) -> Self {
        Self { space, id }
    }

    pub fn display(&self) -> String {
        format!("{}{}", self.space.prefix() as char, self.id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElemType {
    Int,
    Float,
    Str,
}

impl ElemType {
    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(ElemType::Int),
            2 => Some(ElemType::Float),
            3 => Some(ElemType::Str),
            _ => None,
        }
    }

    pub const fn default_value(self) -> Value {
        match self {
            ElemType::Int => Value::Int(0),
            ElemType::Float => Value::Float(0.0),
            ElemType::Str => Value::Str(Vec::new()),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            ElemType::Int => "INT",
            ElemType::Float => "FLT",
            ElemType::Str => "STR",
        }
    }
}

fn format_float(v: f64) -> String {
    if v.is_nan() {
        "nan".to_string()
    } else if v.is_infinite() {
        if v > 0.0 {
            "inf".to_string()
        } else {
            "-inf".to_string()
        }
    } else if v == v.trunc() && v.abs() < 1e15 {
        format!("{v:.1}")
    } else {
        format!("{v:?}")
    }
}

fn type_mix(op: &str, a: &Value, b: &Value) -> yu_diag::Diag {
    fn show(value: &Value) -> String {
        match value {
            Value::Int(v) => v.to_string(),
            Value::Float(v) => format!("{v:?}"),
            Value::Str(bytes) => {
                let head = &bytes[..bytes.len().min(32)];
                let text: String = head
                    .iter()
                    .map(|&b| {
                        if (0x20..0x7f).contains(&b) {
                            b as char
                        } else {
                            '.'
                        }
                    })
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

#[derive(Debug)]
enum SearchIndex {
    Str(rustc_hash::FxHashMap<Box<[u8]>, usize>),
    Int(rustc_hash::FxHashMap<i64, usize>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum SlotData {
    ScalarInt(i64),
    Int(Vec<i64>),
    Float(Vec<f64>),
    Str(Vec<Vec<u8>>),
}

#[derive(Clone, Copy, Debug)]
enum ShiftEnd {
    Uninitialized,
    Full,
    End(usize),
}

#[inline]
fn coerce_int(v: &Value) -> i64 {
    match v {
        Value::Int(i) => *i,
        Value::Float(f) => trunc_f64_to_i64(*f),
        Value::Str(s) => String::from_utf8_lossy(s)
            .trim()
            .parse::<i64>()
            .unwrap_or(0),
    }
}

#[inline]
fn coerce_float(v: &Value) -> f64 {
    match v {
        Value::Int(i) => *i as f64,
        Value::Float(f) => *f,
        Value::Str(s) => String::from_utf8_lossy(s)
            .trim()
            .parse::<f64>()
            .unwrap_or(0.0),
    }
}

#[inline]
fn coerce_str(v: &Value) -> Vec<u8> {
    match v {
        Value::Str(s) => s.clone(),
        Value::Int(i) => i.to_string().into_bytes(),
        Value::Float(f) => format!("{f:.6}").into_bytes(),
    }
}

#[inline]
fn coerce_str_owned(v: Value) -> Vec<u8> {
    match v {
        Value::Str(s) => s,
        Value::Int(i) => i.to_string().into_bytes(),
        Value::Float(f) => format!("{f:.6}").into_bytes(),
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

fn coerce_to(ty: ElemType, v: &Value) -> Value {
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

fn element_count(dims: &[usize]) -> usize {
    if dims.is_empty() {
        1
    } else {
        const MAX_ELEMS: usize = 1 << 26;
        dims.iter()
            .try_fold(1usize, |a, &d| a.checked_mul(d))
            .filter(|n| *n <= MAX_ELEMS)
            .unwrap_or(MAX_ELEMS)
    }
}

pub fn linear_offset(dims: &[usize], indices: &[i64]) -> Result<usize, yu_diag::Diag> {
    linear_offset_for(None, dims, indices)
}

fn array_index_bounds_error(
    var: Option<VarRef>,
    k: usize,
    idx: i64,
    dim: usize,
    dims: &[usize],
    negative: bool,
) -> yu_diag::Diag {
    let who = var.map(|v| format!("{} ", v.display())).unwrap_or_default();
    let detail = if negative && dim == 0 {
        format!(
            "{who} index [{k}] is negative: {idx} (dims {dims:?}); official 0x4284b9's unsigned comparison underflows and lets it pass when a dim is 0,\
             then reads out of bounds; the kernel rejects out-of-bounds access to empty arrays (DIV-RT-002)"
        )
    } else if negative {
        format!(
            "{who} index [{k}] is negative: {idx} (dims {dims:?}); official reports 0x1a202 as an unsigned out-of-bounds\
             (0.495 0x4284b9 cmp/ja; manual says negative value specified), ignoring this access (DIV-RT-002)"
        )
    } else {
        format!(
            "{who} index [{k}]={idx} out of bounds (dimension {k} length {dim}, all dims {dims:?});\
             official reports 0x1a202 and takes the script error path; ignoring this access (DIV-RT-002)"
        )
    };
    diag::recoverable(code::rt::VAR_SHAPE, Boundary::Script, detail)
}

pub fn linear_offset_for(
    var: Option<VarRef>,
    dims: &[usize],
    indices: &[i64],
) -> Result<usize, yu_diag::Diag> {
    if indices.len() != dims.len() {
        return Err(diag::fatal(
            code::rt::VAR_SHAPE,
            Boundary::Script,
            format!(
                "array dimension mismatch: target has {} dimensions, got {} indices",
                dims.len(),
                indices.len()
            ),
        ));
    }
    let mut flat: usize = 0;
    for (k, (&dim, &idx)) in dims.iter().zip(indices.iter()).enumerate() {
        if idx < 0 {
            return Err(array_index_bounds_error(var, k, idx, dim, dims, true));
        }
        let idx = idx as usize;
        if idx >= dim {
            return Err(array_index_bounds_error(
                var, k, idx as i64, dim, dims, false,
            ));
        }
        flat = flat * dim + idx;
    }
    Ok(flat)
}

pub fn linear_offset_prefix_for(
    var: Option<VarRef>,
    dims: &[usize],
    indices: &[i64],
) -> Result<usize, yu_diag::Diag> {
    if indices.len() > dims.len() {
        return Err(diag::fatal(
            code::rt::VAR_SHAPE,
            Boundary::Script,
            format!(
                "array dimension mismatch: target has {} dimensions, got {} indices",
                dims.len(),
                indices.len()
            ),
        ));
    }
    let mut flat: usize = 0;
    for (k, &idx) in indices.iter().enumerate() {
        let dim = dims[k];
        if idx < 0 {
            return Err(array_index_bounds_error(var, k, idx, dim, dims, true));
        }
        let idx = idx as usize;
        if idx >= dim {
            return Err(array_index_bounds_error(
                var, k, idx as i64, dim, dims, false,
            ));
        }
        flat = flat * dim + idx;
    }
    Ok(flat)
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
