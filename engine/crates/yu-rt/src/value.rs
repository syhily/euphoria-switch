use yu_log::Boundary;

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

    pub fn to_int_param(&self) -> Result<i64, yu_log::Diag> {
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

    pub fn truthy(&self) -> Result<bool, yu_log::Diag> {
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

    pub fn add(&self, rhs: &Value) -> Result<Value, yu_log::Diag> {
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

    pub fn sub(&self, rhs: &Value) -> Result<Value, yu_log::Diag> {
        match (self, rhs) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a.wrapping_sub(*b))),
            _ => match (self.as_f64(), rhs.as_f64()) {
                (Some(a), Some(b)) => Ok(Value::Float(a - b)),
                _ => Err(type_mix("-", self, rhs)),
            },
        }
    }

    pub fn mul(&self, rhs: &Value) -> Result<Value, yu_log::Diag> {
        match (self, rhs) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a.wrapping_mul(*b))),
            _ => match (self.as_f64(), rhs.as_f64()) {
                (Some(a), Some(b)) => Ok(Value::Float(a * b)),
                _ => Err(type_mix("*", self, rhs)),
            },
        }
    }

    pub fn div(&self, rhs: &Value) -> Result<Value, yu_log::Diag> {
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

    pub fn rem(&self, rhs: &Value) -> Result<Value, yu_log::Diag> {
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

    pub fn eq(&self, rhs: &Value) -> Result<bool, yu_log::Diag> {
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

    pub fn ne(&self, rhs: &Value) -> Result<bool, yu_log::Diag> {
        Ok(!self.eq(rhs)?)
    }

    fn ordering_number(&self) -> f64 {
        match self {
            Value::Int(v) => *v as f64,
            Value::Float(v) => *v,
            Value::Str(_) => 0.0,
        }
    }

    fn cmp(&self, rhs: &Value) -> Result<std::cmp::Ordering, yu_log::Diag> {
        let (a, b) = (self.ordering_number(), rhs.ordering_number());
        Ok(match a.partial_cmp(&b) {
            Some(o) => o,
            None => std::cmp::Ordering::Greater,
        })
    }

    pub fn lt(&self, rhs: &Value) -> Result<bool, yu_log::Diag> {
        Ok(self.cmp(rhs)? == std::cmp::Ordering::Less)
    }
    pub fn le(&self, rhs: &Value) -> Result<bool, yu_log::Diag> {
        Ok(self.cmp(rhs)? != std::cmp::Ordering::Greater)
    }
    pub fn gt(&self, rhs: &Value) -> Result<bool, yu_log::Diag> {
        Ok(self.cmp(rhs)? == std::cmp::Ordering::Greater)
    }
    pub fn ge(&self, rhs: &Value) -> Result<bool, yu_log::Diag> {
        Ok(self.cmp(rhs)? != std::cmp::Ordering::Less)
    }

    pub fn bitand(&self, rhs: &Value) -> Result<Value, yu_log::Diag> {
        match (self, rhs) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a & b)),
            _ => Err(type_mix("&", self, rhs)),
        }
    }
    pub fn bitor(&self, rhs: &Value) -> Result<Value, yu_log::Diag> {
        match (self, rhs) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a | b)),
            _ => Err(type_mix("|", self, rhs)),
        }
    }
    pub fn bitxor(&self, rhs: &Value) -> Result<Value, yu_log::Diag> {
        match (self, rhs) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a ^ b)),
            _ => Err(type_mix("^", self, rhs)),
        }
    }

    pub fn logand(&self, rhs: &Value) -> Result<Value, yu_log::Diag> {
        Ok(Value::Int((self.truthy()? && rhs.truthy()?) as i64))
    }
    pub fn logor(&self, rhs: &Value) -> Result<Value, yu_log::Diag> {
        Ok(Value::Int((self.truthy()? || rhs.truthy()?) as i64))
    }

    pub fn neg(&self) -> Result<Value, yu_log::Diag> {
        match self {
            Value::Int(v) => Ok(Value::Int(v.wrapping_neg())),
            Value::Float(v) => Ok(Value::Float(-v)),
            Value::Str(_) => Err(type_mix("unary -", self, self)),
        }
    }

    pub fn cast_to_str(&self) -> Result<Value, yu_log::Diag> {
        Ok(match self {
            Value::Str(_) => self.clone(),
            Value::Int(v) => Value::Str(v.to_string().into_bytes()),
            Value::Float(v) => Value::Str(format!("{v:.6}").into_bytes()),
        })
    }

    pub fn cast_to_int(&self) -> Result<Value, yu_log::Diag> {
        match self {
            Value::Int(_) => Ok(self.clone()),
            Value::Float(v) => Ok(Value::Int(trunc_f64_to_i64(*v))),
            Value::Str(bytes) => {
                let text = String::from_utf8_lossy(bytes);
                let t = text.trim();

                if t.is_empty() {
                    return Ok(Value::Int(0));
                }
                let parsed =
                    if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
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
                        format!(
                            "string-to-number conversion failed: {t:?} (manual: β version uncertain; DIV-RT-002)"
                        ),
                    )),
                }
            }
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

fn type_mix(op: &str, a: &Value, b: &Value) -> yu_log::Diag {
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
pub(crate) enum SlotData {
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

#[derive(Debug)]
pub struct VarSlot {
    pub ty: ElemType,
    pub dims: Vec<usize>,
    pub(crate) storage: SlotData,
    shift_end: ShiftEnd,
    search_hits: u16,
    search_index: Option<Box<SearchIndex>>,
}

impl Clone for VarSlot {
    fn clone(&self) -> Self {
        Self {
            ty: self.ty,
            dims: self.dims.clone(),
            storage: self.storage.clone(),
            shift_end: ShiftEnd::Uninitialized,
            search_hits: 0,
            search_index: None,
        }
    }
}

impl PartialEq for VarSlot {
    fn eq(&self, other: &Self) -> bool {
        self.ty == other.ty && self.dims == other.dims && self.storage == other.storage
    }
}

impl VarSlot {
    pub fn new(ty: ElemType, dims: &[usize], init: &Value) -> Self {
        let n = element_count(dims);
        let storage = match ty {
            ElemType::Int if dims.is_empty() => SlotData::ScalarInt(coerce_int(init)),
            ElemType::Int => SlotData::Int(vec![coerce_int(init); n]),
            ElemType::Float => SlotData::Float(vec![coerce_float(init); n]),
            ElemType::Str => SlotData::Str(vec![coerce_str(init); n]),
        };
        Self {
            ty,
            dims: dims.to_vec(),
            storage,
            shift_end: ShiftEnd::Uninitialized,
            search_hits: 0,
            search_index: None,
        }
    }

    pub fn is_scalar(&self) -> bool {
        self.dims.is_empty()
    }

    pub fn len(&self) -> usize {
        match &self.storage {
            SlotData::ScalarInt(_) => 1,
            SlotData::Int(v) => v.len(),
            SlotData::Float(v) => v.len(),
            SlotData::Str(v) => v.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn first_value(&self) -> Option<Value> {
        (!self.is_empty()).then(|| self.get_value(0))
    }

    pub fn to_values(&self) -> Vec<Value> {
        match &self.storage {
            SlotData::ScalarInt(v) => vec![Value::Int(*v)],
            SlotData::Int(v) => v.iter().copied().map(Value::Int).collect(),
            SlotData::Float(v) => v.iter().copied().map(Value::Float).collect(),
            SlotData::Str(v) => v.iter().cloned().map(Value::Str).collect(),
        }
    }

    #[inline]
    fn get_value(&self, flat: usize) -> Value {
        match &self.storage {
            SlotData::ScalarInt(v) => Value::Int(*v),
            SlotData::Int(v) => Value::Int(v[flat]),
            SlotData::Float(v) => Value::Float(v[flat]),
            SlotData::Str(v) => Value::Str(v[flat].clone()),
        }
    }

    #[inline]
    fn set_value(&mut self, flat: usize, value: &Value) {
        match &mut self.storage {
            SlotData::ScalarInt(v) => *v = coerce_int(value),
            SlotData::Int(v) => v[flat] = coerce_int(value),
            SlotData::Float(v) => v[flat] = coerce_float(value),
            SlotData::Str(v) => v[flat] = coerce_str(value),
        }
    }

    #[inline]
    fn set_value_owned(&mut self, flat: usize, value: Value) {
        match &mut self.storage {
            SlotData::ScalarInt(v) => *v = coerce_int(&value),
            SlotData::Int(v) => v[flat] = coerce_int(&value),
            SlotData::Float(v) => v[flat] = coerce_float(&value),
            SlotData::Str(v) => v[flat] = coerce_str_owned(value),
        }
    }

    fn reset(&mut self, init: &Value) {
        match &mut self.storage {
            SlotData::ScalarInt(v) => *v = coerce_int(init),
            SlotData::Int(v) => v.fill(coerce_int(init)),
            SlotData::Float(v) => v.fill(coerce_float(init)),
            SlotData::Str(v) => {
                let value = coerce_str(init);
                for slot in v {
                    slot.clone_from(&value);
                }
            }
        }
    }

    fn resize(&mut self, new_len: usize) {
        match &mut self.storage {
            SlotData::ScalarInt(_) => {}
            SlotData::Int(values) => values.resize(new_len, 0),
            SlotData::Float(values) => values.resize(new_len, 0.0),
            SlotData::Str(values) => values.resize_with(new_len, Vec::new),
        }
    }

    fn shift(&mut self, pos: usize, capacity: usize, push: bool) {
        if matches!(self.storage, SlotData::ScalarInt(_)) {
            return;
        }
        let last = match &self.storage {
            SlotData::Int(v) => v.iter().rposition(|&x| x != 0),
            SlotData::Float(v) => v.iter().rposition(|x| x.to_bits() != 0),
            SlotData::Str(v) => v.iter().rposition(|x| !x.is_empty()),
            SlotData::ScalarInt(_) => unreachable!(),
        };
        let end = match self.shift_end {
            ShiftEnd::Uninitialized => {
                let end = last.map_or(0, |i| i + 1);
                self.shift_end = ShiftEnd::End(end);
                end
            }
            ShiftEnd::Full => capacity,
            ShiftEnd::End(end) => end,
        };
        if pos >= end {
            return;
        }
        let len = if push {
            let end = (end + 1).min(capacity);
            self.shift_end = ShiftEnd::End(end);
            end
        } else {
            self.shift_end = ShiftEnd::End(end - 1);
            end
        };
        macro_rules! shift_values {
            ($values:expr, $default:expr) => {
                if push {
                    $values[pos..len].rotate_right(1);
                    $values[pos] = $default;
                } else {
                    $values[pos..len].rotate_left(1);
                    $values[len - 1] = $default;
                }
            };
        }
        match &mut self.storage {
            SlotData::ScalarInt(_) => {}
            SlotData::Int(values) => shift_values!(values, 0),
            SlotData::Float(values) => shift_values!(values, 0.0),
            SlotData::Str(values) => {
                if push {
                    values[pos..len].rotate_right(1);
                    values[pos].clear();
                } else {
                    values[pos..len].rotate_left(1);
                    values[len - 1].clear();
                }
            }
        }
    }

    fn fill_int_range(&mut self, start: usize, end: usize, value: i64) {
        if let SlotData::Int(values) = &mut self.storage {
            values[start..end].fill(value);
        }
    }

    fn fill_str_range(&mut self, start: usize, end: usize, bytes: &[u8]) {
        if let SlotData::Str(values) = &mut self.storage {
            for value in &mut values[start..end] {
                value.clear();
                value.extend_from_slice(bytes);
            }
        }
    }

    #[inline]
    fn note_write(&mut self, end: usize) {
        self.shift_end = if end == usize::MAX {
            ShiftEnd::Full
        } else {
            match self.shift_end {
                ShiftEnd::Full => ShiftEnd::Full,
                ShiftEnd::Uninitialized => ShiftEnd::End(end),
                ShiftEnd::End(current) => ShiftEnd::End(current.max(end)),
            }
        };
        self.invalidate_search();
    }

    fn invalidate_search(&mut self) {
        self.search_hits = 0;
        self.search_index = None;
    }

    fn ensure_str_index(&mut self) -> Option<&rustc_hash::FxHashMap<Box<[u8]>, usize>> {
        let SlotData::Str(values) = &self.storage else {
            return None;
        };
        if self.search_index.is_none() {
            if values.len() < 16 {
                return None;
            }
            self.search_hits = self.search_hits.saturating_add(1);
            if self.search_hits < 4 {
                return None;
            }
            let mut map =
                rustc_hash::FxHashMap::with_capacity_and_hasher(values.len(), Default::default());
            for (index, bytes) in values.iter().enumerate() {
                if !map.contains_key(bytes.as_slice()) {
                    map.insert(bytes.as_slice().into(), index);
                }
            }
            self.search_index = Some(Box::new(SearchIndex::Str(map)));
        }
        match self.search_index.as_deref() {
            Some(SearchIndex::Str(map)) => Some(map),
            _ => None,
        }
    }

    fn ensure_int_index(&mut self) -> Option<&rustc_hash::FxHashMap<i64, usize>> {
        let values = match &self.storage {
            SlotData::ScalarInt(value) => std::slice::from_ref(value),
            SlotData::Int(values) => values,
            _ => return None,
        };
        if self.search_index.is_none() {
            if values.len() < 16 {
                return None;
            }
            self.search_hits = self.search_hits.saturating_add(1);
            if self.search_hits < 4 {
                return None;
            }
            let mut map =
                rustc_hash::FxHashMap::with_capacity_and_hasher(values.len(), Default::default());
            for (index, value) in values.iter().enumerate() {
                map.entry(*value).or_insert(index);
            }
            self.search_index = Some(Box::new(SearchIndex::Int(map)));
        }
        match self.search_index.as_deref() {
            Some(SearchIndex::Int(map)) => Some(map),
            _ => None,
        }
    }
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

pub(crate) fn trunc_f64_to_i64(f: f64) -> i64 {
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

pub fn linear_offset(dims: &[usize], indices: &[i64]) -> Result<usize, yu_log::Diag> {
    linear_offset_for(None, dims, indices)
}

fn array_index_bounds_error(
    var: Option<VarRef>,
    k: usize,
    idx: i64,
    dim: usize,
    dims: &[usize],
    negative: bool,
) -> yu_log::Diag {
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
) -> Result<usize, yu_log::Diag> {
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
) -> Result<usize, yu_log::Diag> {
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
fn int_compound_op(op: u8, cur: i64, rhs: i64) -> Option<i64> {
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

    #[inline]
    fn cell(&self, r: VarRef) -> Option<&VarSlot> {
        let index = usize::from(r.id);
        if index >= DENSE_CAP {
            return self.overflow.get(&(r.space, r.id));
        }
        self.dense[dense_index(r.space)]
            .get(index)
            .and_then(Option::as_ref)
    }

    #[inline]
    fn cell_mut(&mut self, r: VarRef) -> Option<&mut VarSlot> {
        let index = usize::from(r.id);
        if index >= DENSE_CAP {
            return self.overflow.get_mut(&(r.space, r.id));
        }
        self.dense[dense_index(r.space)]
            .get_mut(index)
            .and_then(Option::as_mut)
    }

    pub fn is_declared(&self, r: VarRef) -> bool {
        self.cell(r).is_some()
    }

    #[inline]
    pub fn scalar_int(&self, r: VarRef) -> Option<i64> {
        let slot = self.cell(r)?;
        if !slot.is_scalar() {
            return None;
        }
        match &slot.storage {
            SlotData::ScalarInt(v) => Some(*v),
            _ => None,
        }
    }

    #[inline]
    pub fn scalar_str(&self, r: VarRef) -> Option<&[u8]> {
        let slot = self.cell(r)?;
        if !slot.is_scalar() {
            return None;
        }
        match &slot.storage {
            SlotData::Str(v) if v.len() == 1 => Some(v[0].as_slice()),
            _ => None,
        }
    }

    #[inline]
    pub fn array_int_1d(&self, r: VarRef, idx: i64) -> Option<i64> {
        let slot = self.cell(r)?;
        if slot.dims.len() != 1 || idx < 0 {
            return None;
        }
        let i = idx as usize;
        if i >= slot.dims[0] {
            return None;
        }
        match &slot.storage {
            SlotData::Int(v) => v.get(i).copied(),
            _ => None,
        }
    }

    #[inline]
    pub fn array_int_2d(&self, r: VarRef, i0: i64, i1: i64) -> Option<i64> {
        let slot = self.cell(r)?;
        if slot.dims.len() != 2 || i0 < 0 || i1 < 0 {
            return None;
        }
        let d0 = slot.dims[0];
        let d1 = slot.dims[1];
        let u0 = i0 as usize;
        let u1 = i1 as usize;
        if u0 >= d0 || u1 >= d1 {
            return None;
        }
        match &slot.storage {
            SlotData::Int(v) => v.get(u0 * d1 + u1).copied(),
            _ => None,
        }
    }

    #[cfg(any(yu_aot, test))]
    #[inline]
    pub(crate) fn int_row_window<const N: usize>(
        &self,
        r: VarRef,
        row: i64,
        start: usize,
    ) -> Option<[i64; N]> {
        let slot = self.cell(r)?;
        let ([rows, cols], SlotData::Int(values)) = (slot.dims.as_slice(), &slot.storage) else {
            return None;
        };
        let row = usize::try_from(row).ok()?;
        if row >= *rows || start.checked_add(N)? > *cols {
            return None;
        }
        let offset = row.checked_mul(*cols)?.checked_add(start)?;
        values.get(offset..)?.first_chunk::<N>().copied()
    }

    #[inline]
    pub fn array_int_nd(&self, r: VarRef, indices: &[i64]) -> Option<i64> {
        let slot = self.cell(r)?;
        if slot.dims.len() != indices.len() {
            return None;
        }
        let mut flat = 0usize;
        for (&dim, &idx) in slot.dims.iter().zip(indices.iter()) {
            if idx < 0 {
                return None;
            }
            let u = idx as usize;
            if u >= dim {
                return None;
            }
            flat = flat * dim + u;
        }
        match &slot.storage {
            SlotData::Int(v) => v.get(flat).copied(),
            _ => None,
        }
    }

    #[inline]
    pub fn array_str_1d(&self, r: VarRef, idx: i64) -> Option<&[u8]> {
        let slot = self.cell(r)?;
        if slot.dims.len() != 1 || idx < 0 {
            return None;
        }
        let i = idx as usize;
        if i >= slot.dims[0] {
            return None;
        }
        match &slot.storage {
            SlotData::Str(v) => v.get(i).map(Vec::as_slice),
            _ => None,
        }
    }

    #[inline]
    pub fn write_scalar_int_op(&mut self, r: VarRef, op: u8, rhs: i64) -> bool {
        let Some(slot) = self.cell_mut(r) else {
            return false;
        };
        if !slot.is_scalar() || slot.ty != ElemType::Int {
            return false;
        }
        let SlotData::ScalarInt(cur) = &mut slot.storage else {
            return false;
        };
        let next = if op == 0 {
            rhs
        } else {
            let Some(v) = int_compound_op(op, *cur, rhs) else {
                return false;
            };
            v
        };
        *cur = next;
        self.bump();
        true
    }

    #[cfg(any(yu_aot, test))]
    pub(crate) fn write_skipped_counter(&mut self, r: VarRef, skipped: usize) -> bool {
        if skipped == 0 || !self.write_scalar_int_op(r, 0, skipped as i64) {
            return false;
        }
        self.generation = self.generation.wrapping_add(skipped as u64 - 1);
        true
    }

    #[inline]
    pub fn write_array_int_op(&mut self, r: VarRef, indices: &[i64], op: u8, rhs: i64) -> bool {
        let Some(slot) = self.cell_mut(r) else {
            return false;
        };
        if slot.ty != ElemType::Int || slot.dims.len() != indices.len() {
            return false;
        }
        let mut flat = 0usize;
        for (&dim, &idx) in slot.dims.iter().zip(indices.iter()) {
            if idx < 0 {
                return false;
            }
            let u = idx as usize;
            if u >= dim {
                return false;
            }
            flat = flat * dim + u;
        }
        let SlotData::Int(values) = &mut slot.storage else {
            return false;
        };
        let Some(cell) = values.get_mut(flat) else {
            return false;
        };
        let next = if op == 0 {
            rhs
        } else {
            let Some(v) = int_compound_op(op, *cell, rhs) else {
                return false;
            };
            v
        };
        *cell = next;
        slot.note_write(flat + 1);
        self.bump();
        true
    }

    pub fn write_int_op(&mut self, r: VarRef, indices: &[i64], op: u8, rhs: i64) -> bool {
        if indices.is_empty() && self.write_scalar_int_op(r, op, rhs) {
            return true;
        }
        self.write_array_int_op(r, indices, op, rhs)
    }

    #[cfg(any(yu_aot, test))]
    pub(crate) fn clear_rows(&mut self, ids: [u16; 4], rows: usize, cols: usize) -> bool {
        if rows == 0 || cols == 0 {
            return false;
        }
        let [row, flags, ints, strs] = ids.map(usize::from);
        let [numbers, strings] = &mut self.dense;
        let Ok([Some(row), Some(flags), Some(ints)]) = numbers.get_disjoint_mut([row, flags, ints])
        else {
            return false;
        };
        let Some(Some(strs)) = strings.get_mut(strs) else {
            return false;
        };
        let stride = |slot: &VarSlot| {
            let [height, width] = slot.dims.as_slice() else {
                return None;
            };
            (rows <= *height && cols < *width && height.checked_mul(*width)? == slot.len())
                .then_some(*width)
        };
        let (Some(i_stride), Some(s_stride)) = (stride(ints), stride(strs)) else {
            return false;
        };
        if !row.is_scalar()
            || !matches!(flags.dims.as_slice(), [len] if *len >= rows && *len == flags.len())
        {
            return false;
        }
        let (
            SlotData::ScalarInt(counter),
            SlotData::Int(bits),
            SlotData::Int(nums),
            SlotData::Str(texts),
        ) = (
            &mut row.storage,
            &mut flags.storage,
            &mut ints.storage,
            &mut strs.storage,
        )
        else {
            return false;
        };
        *counter = rows as i64;
        bits[..rows].fill(0);
        for row in nums.chunks_exact_mut(i_stride).take(rows) {
            row[1..=cols].fill(0);
        }
        for row in texts.chunks_exact_mut(s_stride).take(rows) {
            for text in &mut row[1..=cols] {
                text.clear();
            }
        }
        flags.invalidate_search();
        ints.invalidate_search();
        strs.invalidate_search();
        self.generation = self.generation.wrapping_add(4 * rows as u64);
        true
    }

    pub(crate) fn transfer_row(
        &mut self,
        src: VarRef,
        src_row: usize,
        dst: VarRef,
        dst_row: usize,
        count: usize,
    ) -> bool {
        if src.space != dst.space || count == 0 {
            return false;
        }
        let table = &mut self.dense[dense_index(src.space)];
        let Ok([src, dst]) = table.get_disjoint_mut([usize::from(src.id), usize::from(dst.id)])
        else {
            return false;
        };
        let (Some(src), Some(dst)) = (src.as_ref(), dst.as_mut()) else {
            return false;
        };
        let range = |slot: &VarSlot, row: usize| {
            let [rows, cols] = slot.dims.as_slice() else {
                return None;
            };
            if row >= *rows || count >= *cols || rows.checked_mul(*cols)? != slot.len() {
                return None;
            }
            let start = row * cols + 1;
            Some(start..start + count)
        };
        let (Some(from), Some(to)) = (range(src, src_row), range(dst, dst_row)) else {
            return false;
        };
        match (&src.storage, &mut dst.storage) {
            (SlotData::Int(a), SlotData::Int(b)) => b[to].copy_from_slice(&a[from]),
            (SlotData::Str(a), SlotData::Str(b)) => b[to].clone_from_slice(&a[from]),
            _ => return false,
        }
        dst.invalidate_search();
        self.generation = self.generation.wrapping_add(count as u64);
        true
    }

    #[cfg(any(yu_aot, test))]
    pub(crate) fn move_rows_down(
        &mut self,
        arrays: &[VarRef],
        indices: [VarRef; 3],
        last: usize,
        rows: usize,
        start: usize,
        count: usize,
    ) -> bool {
        let Some(dst) = last.checked_add(1) else {
            return false;
        };
        let Some(first) = dst.checked_sub(rows) else {
            return false;
        };
        let Some(end) = start.checked_add(count) else {
            return false;
        };
        if rows == 0
            || count == 0
            || arrays.is_empty()
            || indices.iter().any(|&id| self.scalar_int(id).is_none())
        {
            return false;
        }
        for &id in arrays {
            let Some(slot) = self.cell(id) else {
                return false;
            };
            let [height, width] = slot.dims.as_slice() else {
                return false;
            };
            if dst >= *height
                || end > *width
                || !matches!(slot.storage, SlotData::Int(_))
                || height.checked_mul(*width) != Some(slot.len())
            {
                return false;
            }
        }
        for &id in arrays {
            let slot = self.cell_mut(id).expect("validated array");
            let width = slot.dims[1];
            let SlotData::Int(values) = &mut slot.storage else {
                unreachable!()
            };
            if width == count {
                values.copy_within(first * width..dst * width, (first + 1) * width);
            } else {
                for row in (first..dst).rev() {
                    let offset = row * width + start;
                    values.copy_within(offset..offset + count, offset + width);
                }
            }
            slot.invalidate_search();
        }
        let writes = rows as u64 * (2 + (arrays.len() as u64 + 1) * count as u64);
        self.generation = self.generation.wrapping_add(writes - 3);
        for (id, value) in indices.into_iter().zip([first, first + 1, end - 1]) {
            self.write_scalar_int_op(id, 0, value as i64);
        }
        true
    }

    pub(crate) fn copy_int_rows(
        &mut self,
        arrays: &[VarRef],
        src: usize,
        dst: usize,
        column: VarRef,
        start: usize,
        count: usize,
    ) -> bool {
        if count == 0 || self.scalar_int(column).is_none() {
            return false;
        }
        let Some(end) = start.checked_add(count) else {
            return false;
        };
        for &var in arrays {
            let Some(slot) = self.cell(var) else {
                return false;
            };
            let [rows, cols] = slot.dims.as_slice() else {
                return false;
            };
            if !matches!(slot.storage, SlotData::Int(_))
                || src.max(dst) >= *rows
                || end > *cols
                || rows.checked_mul(*cols) != Some(slot.len())
            {
                return false;
            }
        }
        for &var in arrays {
            let slot = self.cell_mut(var).expect("validated array");
            let width = slot.dims[1];
            let SlotData::Int(values) = &mut slot.storage else {
                unreachable!()
            };
            values.copy_within(src * width + start..src * width + end, dst * width + start);
            slot.invalidate_search();
        }
        self.generation = self
            .generation
            .wrapping_add((count as u64).wrapping_mul(arrays.len() as u64 + 1) - 1);
        self.write_scalar_int_op(column, 0, (end - 1) as i64)
    }

    pub fn fill_1d_int(&mut self, r: VarRef, start: usize, count: usize, value: i64) -> bool {
        let Some(slot) = self.cell_mut(r) else {
            return false;
        };
        if slot.ty != ElemType::Int || slot.dims.len() != 1 {
            return false;
        }
        let Some(end) = start.checked_add(count) else {
            return false;
        };
        if end > slot.dims[0] || end > slot.len() {
            return false;
        }
        slot.fill_int_range(start, end, value);
        slot.note_write(end);
        self.bump();
        true
    }

    pub fn fill_1d_str(&mut self, r: VarRef, start: usize, count: usize, bytes: &[u8]) -> bool {
        let Some(slot) = self.cell_mut(r) else {
            return false;
        };
        if slot.ty != ElemType::Str || slot.dims.len() != 1 {
            return false;
        }
        let Some(end) = start.checked_add(count) else {
            return false;
        };
        if end > slot.dims[0] || end > slot.len() {
            return false;
        }
        slot.fill_str_range(start, end, bytes);
        slot.note_write(end);
        self.bump();
        true
    }

    pub fn fill_2d_row_int(
        &mut self,
        r: VarRef,
        row: usize,
        start: usize,
        count: usize,
        value: i64,
    ) -> bool {
        let Some(slot) = self.cell_mut(r) else {
            return false;
        };
        if slot.ty != ElemType::Int || slot.dims.len() != 2 {
            return false;
        }
        let (d0, d1) = (slot.dims[0], slot.dims[1]);
        let Some(end) = start.checked_add(count) else {
            return false;
        };
        if row >= d0 || end > d1 {
            return false;
        }
        let base = row * d1;
        if base + end > slot.len() {
            return false;
        }
        slot.fill_int_range(base + start, base + end, value);
        slot.invalidate_search();
        self.bump();
        true
    }

    pub fn fill_2d_row_str(
        &mut self,
        r: VarRef,
        row: usize,
        start: usize,
        count: usize,
        bytes: &[u8],
    ) -> bool {
        let Some(slot) = self.cell_mut(r) else {
            return false;
        };
        if slot.ty != ElemType::Str || slot.dims.len() != 2 {
            return false;
        }
        let (d0, d1) = (slot.dims[0], slot.dims[1]);
        let Some(end) = start.checked_add(count) else {
            return false;
        };
        if row >= d0 || end > d1 {
            return false;
        }
        let base = row * d1;
        if base + end > slot.len() {
            return false;
        }
        slot.fill_str_range(base + start, base + end, bytes);
        slot.invalidate_search();
        self.bump();
        true
    }

    #[inline]
    pub fn write_scalar_str(&mut self, r: VarRef, bytes: &[u8]) -> bool {
        let Some(slot) = self.cell_mut(r) else {
            return false;
        };
        if !slot.is_scalar() || slot.ty != ElemType::Str {
            return false;
        }
        match &mut slot.storage {
            SlotData::Str(values) if values.len() == 1 => {
                values[0].clear();
                values[0].extend_from_slice(bytes);
            }
            _ => return false,
        }
        self.bump();
        true
    }

    pub fn copy_scalar_str(&mut self, dst: VarRef, src: VarRef) -> bool {
        let d_table = dense_index(dst.space);
        let s_table = dense_index(src.space);
        let d_idx = usize::from(dst.id);
        let s_idx = usize::from(src.id);
        if d_table != s_table || d_idx >= DENSE_CAP || s_idx >= DENSE_CAP {
            return false;
        }
        let table = &mut self.dense[d_table];
        if d_idx >= table.len() || s_idx >= table.len() {
            return false;
        }
        if d_idx == s_idx {
            let Some(slot) = table[d_idx].as_ref() else {
                return false;
            };
            if !slot.is_scalar() || slot.ty != ElemType::Str {
                return false;
            }
            self.bump();
            return true;
        }
        let (dst_slot, src_slot) = if d_idx < s_idx {
            let (left, right) = table.split_at_mut(s_idx);
            (left[d_idx].as_mut(), right[0].as_ref())
        } else {
            let (left, right) = table.split_at_mut(d_idx);
            (right[0].as_mut(), left[s_idx].as_ref())
        };
        let (Some(dst_slot), Some(src_slot)) = (dst_slot, src_slot) else {
            return false;
        };
        if !dst_slot.is_scalar()
            || dst_slot.ty != ElemType::Str
            || !src_slot.is_scalar()
            || src_slot.ty != ElemType::Str
        {
            return false;
        }
        let SlotData::Str(src_values) = &src_slot.storage else {
            return false;
        };
        let Some(src_bytes) = src_values.first() else {
            return false;
        };
        let SlotData::Str(dst_values) = &mut dst_slot.storage else {
            return false;
        };
        let Some(dst_bytes) = dst_values.first_mut() else {
            return false;
        };
        dst_bytes.clear();
        dst_bytes.extend_from_slice(src_bytes);
        self.bump();
        true
    }

    #[inline]
    pub fn reset_scalar_int(&mut self, r: VarRef, value: i64) {
        if let Some(slot) = self.cell_mut(r) {
            if slot.ty == ElemType::Int && slot.dims.is_empty() {
                if let SlotData::ScalarInt(slot) = &mut slot.storage {
                    *slot = value;
                    self.bump();
                    return;
                }
            }
        }
        self.declare(r, ElemType::Int, &[], &Value::Int(value));
    }

    #[inline]
    pub fn reset_scalar_float(&mut self, r: VarRef, value: f64) {
        if let Some(slot) = self.cell_mut(r) {
            if slot.ty == ElemType::Float && slot.dims.is_empty() {
                if let SlotData::Float(values) = &mut slot.storage {
                    values[0] = value;
                    self.bump();
                    return;
                }
            }
        }
        self.declare(r, ElemType::Float, &[], &Value::Float(value));
    }

    #[inline]
    pub fn reset_scalar_str(&mut self, r: VarRef, bytes: &[u8]) {
        if let Some(slot) = self.cell_mut(r) {
            if slot.ty == ElemType::Str && slot.dims.is_empty() {
                if let SlotData::Str(values) = &mut slot.storage {
                    let dst = &mut values[0];
                    dst.clear();
                    dst.extend_from_slice(bytes);
                    self.bump();
                    return;
                }
            }
        }
        self.declare(r, ElemType::Str, &[], &Value::Str(bytes.to_vec()));
    }

    pub fn reset_scalar_str_from(&mut self, dst: VarRef, src: VarRef) -> bool {
        if self.copy_scalar_str(dst, src) {
            return true;
        }
        let Some(bytes) = self.scalar_str(src).map(|b| b.to_vec()) else {
            return false;
        };
        self.declare(dst, ElemType::Str, &[], &Value::Str(bytes));
        true
    }

    #[inline]
    pub fn search_1d_int(&mut self, r: VarRef, start: usize, needle: i64) -> Option<Option<usize>> {
        let slot = self.cell_mut(r)?;
        if slot.dims.len() != 1 || slot.ty != ElemType::Int {
            return None;
        }
        if !matches!(slot.storage, SlotData::Int(_)) {
            return None;
        }
        let indexed = slot.ensure_int_index().map(|map| map.get(&needle).copied());
        if let Some(first) = indexed {
            match first {
                None => return Some(None),
                Some(first) if first >= start => return Some(Some(first)),
                Some(_) => {}
            }
        }
        let SlotData::Int(values) = &slot.storage else {
            unreachable!()
        };
        Some(
            values
                .iter()
                .enumerate()
                .skip(start)
                .find_map(|(index, value)| (*value == needle).then_some(index)),
        )
    }

    #[inline]
    pub fn search_1d_str(
        &mut self,
        r: VarRef,
        start: usize,
        needle: &[u8],
    ) -> Option<Option<usize>> {
        let slot = self.cell_mut(r)?;
        if slot.dims.len() != 1 || slot.ty != ElemType::Str {
            return None;
        }
        if !matches!(slot.storage, SlotData::Str(_)) {
            return None;
        }
        let indexed = slot.ensure_str_index().map(|map| map.get(needle).copied());
        if let Some(first) = indexed {
            match first {
                None => return Some(None),
                Some(first) if first >= start => return Some(Some(first)),
                Some(_) => {}
            }
        }
        let SlotData::Str(values) = &slot.storage else {
            unreachable!()
        };
        Some(
            values
                .iter()
                .enumerate()
                .skip(start)
                .find_map(|(index, value)| (value.as_slice() == needle).then_some(index)),
        )
    }

    pub fn slot(&self, r: VarRef) -> Option<&VarSlot> {
        self.cell(r)
    }

    #[must_use]
    pub fn find_by_id(&self, id: u16, prefer: VarSpace) -> Option<VarRef> {
        let index = usize::from(id);
        let prefer_str = matches!(prefer, VarSpace::Dollar | VarSpace::LegacyStr);
        let order = if prefer_str { [1usize, 0] } else { [0usize, 1] };
        if index < DENSE_CAP {
            for table in order {
                if self.dense[table]
                    .get(index)
                    .and_then(Option::as_ref)
                    .is_some()
                {
                    let space = if table == 1 {
                        VarSpace::Dollar
                    } else {
                        VarSpace::At
                    };
                    return Some(VarRef { space, id });
                }
            }
        }
        for table in order {
            let space = if table == 1 {
                VarSpace::Dollar
            } else {
                VarSpace::At
            };
            if self.overflow.contains_key(&(space, id)) {
                return Some(VarRef { space, id });
            }
        }
        None
    }

    pub fn declare(&mut self, r: VarRef, ty: ElemType, dims: &[usize], init: &Value) {
        let slot = VarSlot::new(ty, dims, init);
        let index = usize::from(r.id);
        if index >= DENSE_CAP {
            self.overflow.insert((r.space, r.id), slot);
        } else {
            let table = &mut self.dense[dense_index(r.space)];
            if table.len() <= index {
                table.resize_with(index + 1, || None);
            }
            table[index] = Some(slot);
        }
        self.bump();
    }

    pub fn reset_declared(&mut self, r: VarRef, ty: ElemType, dims: &[usize], init: &Value) {
        if let Some(slot) = self.cell_mut(r) {
            if slot.ty == ty && slot.dims.as_slice() == dims {
                slot.reset(init);
                slot.note_write(usize::MAX);
                self.bump();
                return;
            }
        }
        self.declare(r, ty, dims, init);
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    fn bump(&mut self) {
        self.generation = self.generation.wrapping_add(1);
    }

    pub fn resize_1d(&mut self, r: VarRef, new_len: usize) -> Result<(), yu_log::Diag> {
        const MAX_ELEMS: usize = 1 << 26;
        if new_len > MAX_ELEMS {
            return Err(diag::fatal(
                code::rt::VAR_SHAPE,
                Boundary::Script,
                format!(
                    "DIMSIZE new length {new_len} exceeds the defensive cap {MAX_ELEMS} (malformed script)"
                ),
            ));
        }
        let Some(slot) = self.cell_mut(r) else {
            return Err(diag::fatal(
                code::rt::VAR_UNDECLARED,
                Boundary::Script,
                format!("DIMSIZE target not declared: {}", r.display()),
            ));
        };
        if slot.dims.len() != 1 {
            return Err(diag::fatal(
                code::rt::VAR_SHAPE,
                Boundary::Script,
                format!(
                    "DIMSIZE supports one-dimensional arrays only; target has {} dimensions",
                    slot.dims.len()
                ),
            ));
        }
        let old = slot.dims[0];
        if new_len == old {
            return Ok(());
        }
        slot.resize(new_len);
        slot.dims[0] = new_len;
        slot.shift_end = match slot.shift_end {
            ShiftEnd::Uninitialized => ShiftEnd::Uninitialized,
            ShiftEnd::Full => ShiftEnd::Full,
            ShiftEnd::End(end) => ShiftEnd::End(end.min(new_len)),
        };
        slot.invalidate_search();
        self.bump();
        Ok(())
    }

    pub fn shift_1d(&mut self, r: VarRef, pos: usize, push: bool) -> Result<(), yu_log::Diag> {
        let slot = self.cell_mut(r).ok_or_else(|| {
            diag::unimplemented(
                code::rt::VAR_UNDECLARED,
                Boundary::Script,
                format!("PUSH/POP target not declared: {}", r.display()),
            )
        })?;
        if slot.dims.len() != 1 {
            return Err(diag::fatal(
                code::rt::VAR_SHAPE,
                Boundary::Script,
                "PUSH/POP supports one-dimensional arrays only",
            ));
        }
        let n = slot.dims[0];
        if n > 0 {
            let p = pos.min(n - 1);
            slot.shift(p, n, push);
        }
        slot.invalidate_search();
        self.bump();
        Ok(())
    }

    pub fn declare_if_absent(&mut self, r: VarRef, ty: ElemType, dims: &[usize], init: &Value) {
        if self.cell(r).is_some() {
            return;
        }
        self.declare(r, ty, dims, init);
    }

    pub fn remove(&mut self, r: VarRef) -> Option<VarSlot> {
        let index = usize::from(r.id);
        let removed = if index >= DENSE_CAP {
            self.overflow.remove(&(r.space, r.id))
        } else {
            let table = &mut self.dense[dense_index(r.space)];
            table.get_mut(index).and_then(Option::take)
        };
        if removed.is_some() {
            self.bump();
        }
        removed
    }

    fn flat_offset(
        partial_index: bool,
        r: VarRef,
        dims: &[usize],
        indices: &[i64],
    ) -> Result<usize, yu_log::Diag> {
        match (dims, indices) {
            ([dim], [idx]) => {
                if *idx < 0 {
                    return Err(array_index_bounds_error(Some(r), 0, *idx, *dim, dims, true));
                }
                if *idx as usize >= *dim {
                    return Err(array_index_bounds_error(
                        Some(r),
                        0,
                        *idx,
                        *dim,
                        dims,
                        false,
                    ));
                }
                return Ok(*idx as usize);
            }
            ([d0, d1], [i0, i1]) => {
                for (k, idx, dim) in [(0usize, *i0, *d0), (1, *i1, *d1)] {
                    if idx < 0 {
                        return Err(array_index_bounds_error(Some(r), k, idx, dim, dims, true));
                    }
                    if idx as usize >= dim {
                        return Err(array_index_bounds_error(Some(r), k, idx, dim, dims, false));
                    }
                }
                return Ok(*i0 as usize * *d1 + *i1 as usize);
            }
            ([dim], []) if *dim > 0 => return Ok(0),
            ([d0, d1], []) if *d0 > 0 && *d1 > 0 => return Ok(0),
            _ => {}
        }
        if indices.is_empty() {
            let zeros: smallvec::SmallVec<[i64; 4]> = smallvec::smallvec![0i64; dims.len()];
            linear_offset_for(Some(r), dims, &zeros)
        } else if partial_index && indices.len() < dims.len() {
            linear_offset_prefix_for(Some(r), dims, indices)
        } else {
            linear_offset_for(Some(r), dims, indices)
        }
    }

    pub fn read(&self, r: VarRef, indices: &[i64]) -> Result<Value, yu_log::Diag> {
        let slot = self.cell(r).ok_or_else(|| {



            diag::fatal(
                code::rt::VAR_UNDECLARED,
                Boundary::Script,
                format!(
                    "read of undeclared variable {} (engine error: attempted to use a variable without initialization; declaration comes from project ysv/declare command)",
                    r.display()
                ),
            )
        })?;
        if slot.is_scalar() && indices.is_empty() {
            return Ok(slot.get_value(0));
        }

        let flat = Self::flat_offset(self.partial_index, r, &slot.dims, indices)?;
        Ok(slot.get_value(flat))
    }

    pub fn read_str(&self, r: VarRef, indices: &[i64]) -> Result<Option<&[u8]>, yu_log::Diag> {
        let slot = self.cell(r).ok_or_else(|| {
            diag::fatal(
                code::rt::VAR_UNDECLARED,
                Boundary::Script,
                format!("read from undeclared variable {}", r.display()),
            )
        })?;
        let SlotData::Str(values) = &slot.storage else {
            return Ok(None);
        };
        if slot.is_scalar() && indices.is_empty() {
            return Ok(values.first().map(Vec::as_slice));
        }
        let flat = Self::flat_offset(self.partial_index, r, &slot.dims, indices)?;
        Ok(values.get(flat).map(Vec::as_slice))
    }

    pub fn write(&mut self, r: VarRef, indices: &[i64], value: &Value) -> Result<(), yu_log::Diag> {
        let partial = self.partial_index;
        let slot = self.cell_mut(r).ok_or_else(|| {
            diag::fatal(
                code::rt::VAR_UNDECLARED,
                Boundary::Script,
                format!(
                    "write to undeclared variable {} (engine-family error; declare first or use the project's ysv initial values)",
                    r.display()
                ),
            )
        })?;
        if slot.is_scalar() && indices.is_empty() {
            slot.set_value(0, value);
            self.bump();
            return Ok(());
        }
        let flat = Self::flat_offset(partial, r, &slot.dims, indices)?;
        slot.set_value(flat, value);
        slot.note_write(flat + 1);
        self.bump();
        Ok(())
    }

    pub fn shape(&self, r: VarRef) -> Option<(ElemType, &[usize])> {
        self.cell(r).map(|s| (s.ty, s.dims.as_slice()))
    }

    pub fn write_owned(
        &mut self,
        r: VarRef,
        indices: &[i64],
        value: Value,
    ) -> Result<(), yu_log::Diag> {
        let partial = self.partial_index;
        let slot = self.cell_mut(r).ok_or_else(|| {
            diag::fatal(
                code::rt::VAR_UNDECLARED,
                Boundary::Script,
                format!(
                    "write to undeclared variable {} (engine-family error; declare first or use the project's ysv initial values)",
                    r.display()
                ),
            )
        })?;
        if slot.is_scalar() && indices.is_empty() {
            slot.set_value_owned(0, value);
            self.bump();
            return Ok(());
        }
        let flat = Self::flat_offset(partial, r, &slot.dims, indices)?;
        slot.set_value_owned(flat, value);
        slot.note_write(flat + 1);
        self.bump();
        Ok(())
    }

    pub fn restore_elements(&mut self, r: VarRef, data: Vec<Value>) -> Result<(), yu_log::Diag> {
        let slot = self.cell_mut(r).ok_or_else(|| {
            diag::fatal(
                code::rt::VAR_UNDECLARED,
                Boundary::Script,
                format!(
                    "restore target not declared: {} (manual: declare before loading)",
                    r.display()
                ),
            )
        })?;
        if slot.len() != data.len() {
            return Err(diag::fatal(
                code::rt::VAR_SHAPE,
                Boundary::Script,
                format!(
                    "restore element count mismatch: {} slots {} entries, block has {}",
                    r.display(),
                    slot.len(),
                    data.len()
                ),
            ));
        }
        slot.storage = match slot.ty {
            ElemType::Int if slot.dims.is_empty() => SlotData::ScalarInt(coerce_int(&data[0])),
            ElemType::Int => SlotData::Int(data.iter().map(coerce_int).collect()),
            ElemType::Float => SlotData::Float(data.iter().map(coerce_float).collect()),
            ElemType::Str => SlotData::Str(data.into_iter().map(coerce_str_owned).collect()),
        };
        slot.note_write(usize::MAX);
        self.bump();
        Ok(())
    }

    pub fn search_1d(
        &mut self,
        r: VarRef,
        start: usize,
        needle: &Value,
        ty: ElemType,
    ) -> Option<usize> {
        match (ty, needle) {
            (ElemType::Str, Value::Str(bytes)) => {
                return self.search_1d_str(r, start, bytes).flatten();
            }
            (ElemType::Int, Value::Int(v)) => return self.search_1d_int(r, start, *v).flatten(),
            _ => {}
        }
        let slot = self.cell(r)?;
        for index in start..slot.len() {
            let value = slot.get_value(index);
            let hit = match ty {
                ElemType::Str => {
                    matches!((needle, &value), (Value::Str(a), Value::Str(b)) if a == b)
                }
                _ => needle.as_f64() == value.as_f64(),
            };
            if hit {
                return Some(index);
            }
        }
        None
    }

    pub fn iter(&self) -> impl Iterator<Item = (VarRef, &VarSlot)> {
        let mut rows: Vec<(VarSpace, u16, &VarSlot)> = Vec::with_capacity(self.len());
        for (table_index, table) in self.dense.iter().enumerate() {
            let space = if table_index == 1 {
                VarSpace::Dollar
            } else {
                VarSpace::At
            };
            for (id, cell) in table.iter().enumerate() {
                if let Some(slot) = cell.as_ref() {
                    rows.push((space, id as u16, slot));
                }
            }
        }
        for (&(space, id), slot) in &self.overflow {
            rows.push((space, id, slot));
        }
        rows.sort_unstable_by_key(|(space, id, _)| (*space, *id));
        rows.into_iter()
            .map(|(space, id, slot)| (VarRef { space, id }, slot))
    }

    pub fn len(&self) -> usize {
        let dense: usize = self
            .dense
            .iter()
            .map(|table| table.iter().filter(|cell| cell.is_some()).count())
            .sum();
        dense + self.overflow.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn push_store_row(&self, var: VarRef, slot: &VarSlot, out: &mut String) {
        use std::fmt::Write as _;

        let kind = match slot.ty {
            ElemType::Int => 'I',
            ElemType::Float => 'F',
            ElemType::Str => 'S',
        };
        let _ = write!(out, "{}\t{kind}\t", var.id);
        for dim in &slot.dims {
            let _ = write!(out, "{dim}x");
        }
        let count = slot.dims.iter().product::<usize>().max(1);
        let _ = write!(out, "\t{count}\t");
        let mut index = vec![0i64; slot.dims.len()];
        for flat in 0..count {
            let mut rest = flat;
            for d in (0..slot.dims.len()).rev() {
                index[d] = (rest % slot.dims[d]) as i64;
                rest /= slot.dims[d];
            }
            match self.read(var, &index) {
                Ok(Value::Int(value)) => {
                    let _ = write!(out, "{value} ");
                }
                Ok(Value::Float(value)) => {
                    let _ = write!(out, "{:016x} ", value.to_bits());
                }
                Ok(Value::Str(bytes)) => {
                    for byte in bytes {
                        let _ = write!(out, "{byte:02x}");
                    }
                    out.push(' ');
                }
                Err(_) => out.push_str("ERR "),
            }
        }
        out.pop();
    }

    pub fn store_text(&self) -> String {
        let mut out = String::new();
        for (var, slot) in self.iter() {
            self.push_store_row(var, slot, &mut out);
            out.push('\n');
        }
        out
    }

    pub fn store_fingerprint(&self) -> String {
        let mut fingerprint = [0u8; 32];
        for (var, slot) in self.iter() {
            let mut row = String::new();
            self.push_store_row(var, slot, &mut row);
            let digest = crate::sysvar_abi::sha256_hex(row.as_bytes());
            for index in 0..32 {
                fingerprint[index] ^= u8::from_str_radix(&digest[index * 2..index * 2 + 2], 16)
                    .expect("sha256 hex digit");
            }
        }
        fingerprint
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_fingerprint_is_order_independent_and_value_sensitive() {
        let mut first = VariableStore::new();
        first.declare(
            VarRef::new(VarSpace::At, 7),
            ElemType::Int,
            &[2],
            &Value::Int(3),
        );
        first.declare(
            VarRef::new(VarSpace::Dollar, 9),
            ElemType::Str,
            &[],
            &Value::Str(b"x".to_vec()),
        );
        let mut second = VariableStore::new();
        second.declare(
            VarRef::new(VarSpace::Dollar, 9),
            ElemType::Str,
            &[],
            &Value::Str(b"x".to_vec()),
        );
        second.declare(
            VarRef::new(VarSpace::At, 7),
            ElemType::Int,
            &[2],
            &Value::Int(3),
        );
        assert_eq!(first.store_fingerprint(), second.store_fingerprint());
        assert!(first.write_scalar_str(VarRef::new(VarSpace::Dollar, 9), b"y"));
        assert_ne!(first.store_fingerprint(), second.store_fingerprint());
    }

    #[test]
    fn cast_empty_string_to_int_is_zero() {
        assert_eq!(Value::Str(Vec::new()).cast_to_int().unwrap(), Value::Int(0));
        assert_eq!(
            Value::Str(b"  ".to_vec()).cast_to_int().unwrap(),
            Value::Int(0)
        );
    }

    // Vectors from reverse/evidence/p1_var_save_vectors.json (real 0x44c094 under Unicorn).
    fn ints(store: &VariableStore, r: VarRef, n: usize) -> Vec<i64> {
        (0..n)
            .map(|i| store.read(r, &[i as i64]).unwrap().as_int().unwrap())
            .collect()
    }

    fn strs(store: &VariableStore, r: VarRef, n: usize) -> Vec<Vec<u8>> {
        (0..n)
            .map(|i| match store.read(r, &[i as i64]).unwrap() {
                Value::Str(b) => b,
                _ => Vec::new(),
            })
            .collect()
    }

    /// `p1_var_save_vectors_game.json` against the SDK run: VARACT, VARINFO and the SAVE
    /// serializer's arrays/strings are identical on the game build (its VARACT/VARINFO handlers
    /// live one command later: 0x44c094 -> 0x44d3b8, 0x44d9e0 -> 0x44ed04); the VARINFO error
    /// goes through the game's reporter (0x45cb10 -> 0x45eef0, recorded under its 0.474 label)
    /// with the same error code.
    #[test]
    fn var_save_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/p1_var_save_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/p1_var_save_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        assert_eq!(
            get(&game, "varinfo.strtype.empty.errors"),
            "[[\"0x45cb10\",101450]]"
        );
        let diff = rows(include_str!(
            "../../../../reverse/evidence/p1_var_save_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        assert_eq!(get(&check, "error_reporters.0x45cb10.game"), "\"0x45eef0\"");
        assert_eq!(get(&diff, "twins.varact"), get(&check, "handlers.84.game"));
        assert_eq!(get(&diff, "twins.varinfo"), get(&check, "handlers.85.game"));
        assert_eq!(
            get(&diff, "twins.save_serializer"),
            get(&check, "paired.save_serializer.game")
        );
    }

    /// `reverse/evidence/p1_var_save_vectors.json` `varact_arrays` (real VARACT DIMSIZE / PUSH /
    /// POP on int and string arrays): the resulting values after each command.
    #[test]
    fn dimsize_grow_zero_fills_and_shrink_truncates_per_0474() {
        let evidence = crate::test_evidence::rows(include_str!(
            "../../../../reverse/evidence/p1_var_save_vectors.flat.tsv"
        ));
        let get = |path: &str| crate::test_evidence::get(&evidence, path);
        let values = |path: &str| -> Vec<i64> { crate::test_evidence::ints(get(path)) };
        let mut store = VariableStore::new();
        let r = VarRef::new(VarSpace::At, 1003);
        store.declare(r, ElemType::Int, &[4], &Value::Int(0));
        for (i, v) in [10, 20, 30, 40].into_iter().enumerate() {
            store.write(r, &[i as i64], &Value::Int(v)).unwrap();
        }
        let grow = "varact_arrays.dimsize_grow_4_to_6";
        let dims = values(&format!("{grow}.dims"));
        store.resize_1d(r, dims[0] as usize).unwrap();
        assert_eq!(
            ints(&store, r, dims[0] as usize),
            values(&format!("{grow}.values"))
        );
        let shrink = "varact_arrays.dimsize_shrink_to_3";
        let dims = values(&format!("{shrink}.dims"));
        store.resize_1d(r, dims[0] as usize).unwrap();
        assert_eq!(
            ints(&store, r, dims[0] as usize),
            values(&format!("{shrink}.values"))
        );
        assert!(store.read(r, &[dims[0]]).is_err());
    }

    #[test]
    fn push_pop_shift_and_zero_the_endpoint_per_0474() {
        let evidence = crate::test_evidence::rows(include_str!(
            "../../../../reverse/evidence/p1_var_save_vectors.flat.tsv"
        ));
        let get = |path: &str| crate::test_evidence::get(&evidence, path).to_string();
        let mut store = VariableStore::new();
        let r = VarRef::new(VarSpace::At, 1004);
        for (key, push) in [("push_int_pos1", true), ("pop_int_pos1", false)] {
            store.declare(r, ElemType::Int, &[4], &Value::Int(0));
            for (i, v) in [10, 20, 30, 40].into_iter().enumerate() {
                store.write(r, &[i as i64], &Value::Int(v)).unwrap();
            }
            store.shift_1d(r, 1, push).unwrap();
            assert_eq!(
                ints(&store, r, 4),
                crate::test_evidence::ints(&get(&format!("varact_arrays.{key}.state.values"))),
                "{key}"
            );
        }
        let s = VarRef::new(VarSpace::Dollar, 1005);
        for (key, push) in [("push_str_pos0", true), ("pop_str_pos0", false)] {
            store.declare(s, ElemType::Str, &[3], &Value::Str(Vec::new()));
            for (i, v) in [b"aa".to_vec(), b"bb".to_vec(), b"cc".to_vec()]
                .into_iter()
                .enumerate()
            {
                store.write(s, &[i as i64], &Value::Str(v)).unwrap();
            }
            store.shift_1d(s, 0, push).unwrap();
            let raw = get(&format!("varact_arrays.{key}.values"));
            let want: Vec<Vec<u8>> = raw
                .trim_matches(|c| c == '[' || c == ']')
                .split(',')
                .map(|cell| {
                    cell.trim()
                        .trim_matches('"')
                        .chars()
                        .map(|c| c as u8)
                        .collect()
                })
                .collect();
            assert_eq!(strs(&store, s, 3), want, "{key}");
        }
    }

    #[test]
    fn string_ordering_uses_official_numeric_zero() {
        let name = Value::Str(b"\x83\x6c\x83\x93".to_vec());
        assert!(name.lt(&Value::Int(8192)).unwrap());
        assert!(!name.gt(&Value::Int(8192)).unwrap());
        assert!(name.le(&Value::Int(8192)).unwrap());
        assert!(!name.ge(&Value::Int(8192)).unwrap());

        assert!(Value::Int(8192).gt(&name).unwrap());

        let other = Value::Str(b"abc".to_vec());
        assert!(!name.lt(&other).unwrap());
        assert!(name.le(&other).unwrap());
        assert!(name.ge(&other).unwrap());
    }

    #[test]
    fn row_major_last_dim_fastest() {
        let dims = [2, 3];
        assert_eq!(linear_offset(&dims, &[0, 0]).unwrap(), 0);
        assert_eq!(linear_offset(&dims, &[0, 2]).unwrap(), 2);
        assert_eq!(linear_offset(&dims, &[1, 0]).unwrap(), 3);
        assert_eq!(linear_offset(&dims, &[1, 2]).unwrap(), 5);
    }

    #[test]
    fn prefix_index_uses_provided_rank() {
        let dims = [256, 256];
        assert_eq!(linear_offset_prefix_for(None, &dims, &[129]).unwrap(), 129);
        assert_eq!(
            linear_offset_prefix_for(None, &dims, &[129, 0]).unwrap(),
            129 * 256
        );
        assert_eq!(
            linear_offset_prefix_for(None, &dims, &[1, 2]).unwrap(),
            256 + 2
        );
        assert!(linear_offset_prefix_for(None, &dims, &[256]).is_err());
    }

    #[test]
    fn partial_index_store_is_opt_in() {
        let mut store = VariableStore::new();
        let r = VarRef::new(VarSpace::At, 1177);
        store.declare(r, ElemType::Int, &[256, 256], &Value::Int(0));

        assert!(store.write(r, &[129], &Value::Int(2)).is_err());
        store.partial_index = true;
        store.write(r, &[129], &Value::Int(2)).unwrap();
        assert_eq!(store.read(r, &[129]).unwrap(), Value::Int(2));
        assert_eq!(store.read(r, &[129, 0]).unwrap(), Value::Int(0));
        assert_eq!(store.read(r, &[0, 129]).unwrap(), Value::Int(2));
    }

    #[test]
    fn array_write_fills_scalar_and_reads_zero_element() {
        let mut store = VariableStore::new();
        let r = VarRef::new(VarSpace::At, 1000);
        store.declare(r, ElemType::Int, &[10], &Value::Int(0));
        store.write(r, &[3], &Value::Int(7)).unwrap();

        assert_eq!(store.read(r, &[]).unwrap(), Value::Int(0));
        assert_eq!(store.read(r, &[3]).unwrap(), Value::Int(7));
    }

    #[test]
    fn out_of_range_is_fatal() {
        let mut store = VariableStore::new();
        let r = VarRef::new(VarSpace::At, 1001);
        store.declare(r, ElemType::Int, &[2, 2], &Value::Int(0));
        let d = store.write(r, &[2, 0], &Value::Int(1)).unwrap_err();
        assert_eq!(d.code.as_ref(), code::rt::VAR_SHAPE);
    }

    #[test]
    fn negative_index_is_official_bounds_error() {
        let mut store = VariableStore::new();
        let r = VarRef::new(VarSpace::At, 1002);
        store.declare(r, ElemType::Int, &[50], &Value::Int(0));
        let d = store.read(r, &[-1]).unwrap_err();
        assert_eq!(d.code.as_ref(), code::rt::VAR_SHAPE);
        assert_eq!(d.severity, yu_log::Severity::Recoverable);
        assert!(d.detail.contains("0x1a202"), "{d:?}");

        let d = linear_offset_prefix_for(None, &[50], &[-1]).unwrap_err();
        assert_eq!(d.severity, yu_log::Severity::Recoverable);
    }

    #[test]
    fn float_div_zero_keeps_dividend() {
        assert_eq!(
            Value::Float(5.0).div(&Value::Float(0.0)).unwrap(),
            Value::Float(5.0)
        );
        assert_eq!(
            Value::Float(-5.0).div(&Value::Float(0.0)).unwrap(),
            Value::Float(-5.0)
        );
        assert_eq!(
            Value::Float(0.0).div(&Value::Float(0.0)).unwrap(),
            Value::Float(0.0)
        );
    }

    #[test]
    fn string_concat_and_int_div_zero() {
        let a = Value::Str(b"ABC".to_vec());
        let b = Value::Str(b".BMP".to_vec());
        assert_eq!(a.add(&b).unwrap(), Value::Str(b"ABC.BMP".to_vec()));

        assert_eq!(Value::Int(1).div(&Value::Int(0)).unwrap(), Value::Int(0));
        assert_eq!(Value::Int(7).rem(&Value::Int(0)).unwrap(), Value::Int(0));
    }

    #[test]
    fn float_to_string_is_six_decimals() {
        assert_eq!(
            Value::Float(1.5).cast_to_str().unwrap(),
            Value::Str(b"1.500000".to_vec())
        );
        assert_eq!(
            Value::Int(123).cast_to_str().unwrap(),
            Value::Str(b"123".to_vec())
        );
    }

    #[test]
    fn int_compound_div_and_rem_by_zero_keep_the_value() {
        assert_eq!(int_compound_op(4, 100, 0), Some(100));
        assert_eq!(int_compound_op(5, 100, 0), Some(100));
        assert_eq!(int_compound_op(4, 100, 7), Some(14));
        assert_eq!(int_compound_op(5, -7, 2), Some(-1));
        assert_eq!(int_compound_op(5, i64::MIN, -1), Some(0));
    }

    #[test]
    fn trunc_f64_to_i64_follows_the_x87_integer_indefinite_rule() {
        // RE-EUPHORIA.md §15.3a vectors: toward zero; out-of-range, NaN and infinities -> i64::MIN.
        assert_eq!(trunc_f64_to_i64(1.9), 1);
        assert_eq!(trunc_f64_to_i64(-1.9), -1);
        assert_eq!(trunc_f64_to_i64(9_223_372_036_854_775_808.0), i64::MIN);
        assert_eq!(trunc_f64_to_i64(-9_223_372_036_854_775_808.0), i64::MIN);
        assert_eq!(trunc_f64_to_i64(-9_223_372_036_854_775_809.0e0), i64::MIN);
        assert_eq!(trunc_f64_to_i64(f64::NAN), i64::MIN);
        assert_eq!(trunc_f64_to_i64(f64::INFINITY), i64::MIN);
        assert_eq!(trunc_f64_to_i64(f64::NEG_INFINITY), i64::MIN);
        assert_eq!(Value::Float(2.5e9).to_int_param().unwrap(), 2_500_000_000);
        assert_eq!(Value::Float(f64::NAN).to_int_param().unwrap(), i64::MIN);
    }

    #[test]
    fn to_int_lossy_truncates_float_toward_zero_and_parses_strings() {
        assert_eq!(Value::Float(3.7).to_int_lossy(), 3);
        assert_eq!(Value::Float(-3.7).to_int_lossy(), -3);
        assert_eq!(Value::Float(0.9).to_int_lossy(), 0);
        assert_eq!(Value::Str(b"42".to_vec()).to_int_lossy(), 42);
        assert_eq!(Value::Str(b" 42 ".to_vec()).to_int_lossy(), 42);
        assert_eq!(Value::Str(b"x".to_vec()).to_int_lossy(), 0);
        assert_eq!(Value::Int(-7).to_int_lossy(), -7);

        assert_eq!(
            Value::Float(9_223_372_036_854_775_808.0).to_int_lossy(),
            i64::MIN
        );
        assert_eq!(
            Value::Float(-9_223_372_036_854_775_808.0).to_int_lossy(),
            i64::MIN
        );
        assert_eq!(Value::Float(f64::INFINITY).to_int_lossy(), i64::MIN);
        assert_eq!(Value::Float(f64::NAN).to_int_lossy(), i64::MIN);
    }

    #[test]
    fn search_1d_index_matches_linear_across_duplicates_and_mutations() {
        let mut store = VariableStore::new();
        let s = VarRef::new(VarSpace::Dollar, 1200);
        store.declare(s, ElemType::Str, &[32], &Value::Str(Vec::new()));
        for i in 0..32usize {
            let label = format!("k{}", i % 10);
            store
                .write_owned(s, &[i as i64], Value::Str(label.into_bytes()))
                .unwrap();
        }
        for _ in 0..8 {
            assert_eq!(store.search_1d_str(s, 0, b"k3"), Some(Some(3)));
            assert_eq!(store.search_1d_str(s, 4, b"k3"), Some(Some(13)));
            assert_eq!(store.search_1d_str(s, 24, b"k3"), Some(None));
            assert_eq!(store.search_1d_str(s, 0, b"missing"), Some(None));
        }
        store
            .write_owned(s, &[3], Value::Str(b"replaced".to_vec()))
            .unwrap();
        assert_eq!(store.search_1d_str(s, 0, b"k3"), Some(Some(13)));
        assert_eq!(store.search_1d_str(s, 0, b"replaced"), Some(Some(3)));
        store.shift_1d(s, 0, true).unwrap();
        assert_eq!(store.search_1d_str(s, 0, b"replaced"), Some(Some(4)));
        store.resize_1d(s, 4).unwrap();
        assert_eq!(store.search_1d_str(s, 0, b"replaced"), Some(None));
    }

    #[test]
    fn fast_typed_writes_preserve_semantics_and_fallback_on_mismatch() {
        let mut store = VariableStore::new();
        let a = VarRef::new(VarSpace::At, 1000);
        let f = VarRef::new(VarSpace::At, 1001);
        let s1 = VarRef::new(VarSpace::Dollar, 1002);
        let s2 = VarRef::new(VarSpace::Dollar, 1003);
        store.declare(a, ElemType::Int, &[], &Value::Int(10));
        store.declare(f, ElemType::Float, &[], &Value::Float(1.5));
        store.declare(s1, ElemType::Str, &[], &Value::Str(b"hello".to_vec()));
        store.declare(s2, ElemType::Str, &[], &Value::Str(b"world".to_vec()));

        assert!(store.write_scalar_int_op(a, 1, 5));
        assert_eq!(store.scalar_int(a), Some(15));
        assert!(store.write_scalar_int_op(a, 4, 0));
        assert_eq!(
            store.scalar_int(a),
            Some(15),
            "0x41f90c: /= 0 writes nothing"
        );
        assert!(!store.write_scalar_int_op(f, 0, 7));
        assert!(store.copy_scalar_str(s1, s2));
        assert_eq!(store.scalar_str(s1), Some(b"world".as_slice()));
        assert!(store.copy_scalar_str(s1, s1));
        assert_eq!(store.scalar_str(s1), Some(b"world".as_slice()));
    }

    #[test]
    fn compact_storage_round_trips_and_borrowed_strings_match_values() {
        let mut store = VariableStore::new();
        let scalar = VarRef::new(VarSpace::At, 1400);
        let ints = VarRef::new(VarSpace::At, 1401);
        let floats = VarRef::new(VarSpace::At, 1402);
        let strings = VarRef::new(VarSpace::Dollar, 1403);
        store.declare(scalar, ElemType::Int, &[], &Value::Int(4));
        store.declare(ints, ElemType::Int, &[3], &Value::Int(0));
        store.declare(floats, ElemType::Float, &[2], &Value::Float(0.0));
        store.declare(
            strings,
            ElemType::Str,
            &[2, 2],
            &Value::Str(b"init".to_vec()),
        );
        assert!(matches!(
            store.slot(scalar).unwrap().storage,
            SlotData::ScalarInt(4)
        ));

        let restored = vec![Value::Int(8), Value::Int(13), Value::Int(21)];
        store.restore_elements(ints, restored.clone()).unwrap();
        assert_eq!(store.slot(ints).unwrap().to_values(), restored);
        store.reset_declared(ints, ElemType::Int, &[3], &Value::Int(5));
        assert_eq!(
            store.slot(ints).unwrap().to_values(),
            vec![Value::Int(5); 3]
        );

        store
            .write(strings, &[1, 0], &Value::Str(b"borrowed".to_vec()))
            .unwrap();
        assert_eq!(
            store.read_str(strings, &[]).unwrap(),
            Some(b"init".as_slice())
        );
        assert_eq!(
            store.read_str(strings, &[1, 0]).unwrap(),
            Some(b"borrowed".as_slice())
        );
        let borrowed = store.read_str(strings, &[1, 0]).unwrap().unwrap();
        let SlotData::Str(stored_strings) = &store.slot(strings).unwrap().storage else {
            panic!("string slot");
        };
        assert_eq!(
            borrowed.as_ptr(),
            stored_strings[2].as_ptr(),
            "read_str must borrow the stored allocation"
        );
        assert_eq!(store.read_str(ints, &[0]).unwrap(), None);
        store
            .restore_elements(
                strings,
                vec![
                    Value::Str(b"a".to_vec()),
                    Value::Str(b"b".to_vec()),
                    Value::Str(b"c".to_vec()),
                    Value::Str(b"d".to_vec()),
                ],
            )
            .unwrap();
        assert_eq!(
            store.read_str(strings, &[1, 1]).unwrap(),
            Some(b"d".as_slice())
        );

        store
            .restore_elements(floats, vec![Value::Float(1.25), Value::Float(2.5)])
            .unwrap();
        assert_eq!(
            store.slot(floats).unwrap().first_value(),
            Some(Value::Float(1.25))
        );
    }

    /// `p0_redeclare_vectors.json` `redeclaration` (real INT / FLT / STR handlers): a runtime
    /// redeclaration rewrites the slot's type, clears its dimension sizes (count 1), evaluates
    /// SET through the new type's evaluator (a FLT declaration reads a double tag) and leaves
    /// the other type's buffer pointer alone — `reset_declared` does the same on both builds
    /// (`p0_redeclare_vectors_game.json`: identical).
    #[test]
    fn redeclaration_rewrites_type_clears_dims_and_applies_set_per_the_handlers() {
        use crate::test_evidence::{get, int, rows};
        let cases = [
            (
                include_str!("../../../../reverse/evidence/p0_redeclare_vectors.flat.tsv"),
                None,
            ),
            (
                include_str!("../../../../reverse/evidence/p0_redeclare_vectors_game.flat.tsv"),
                Some(include_str!(
                    "../../../../reverse/evidence/p0_redeclare_vectors_game_diff.flat.tsv"
                )),
            ),
        ];
        for (flat, diff) in cases {
            let evidence = rows(flat);
            if let Some(diff) = diff {
                assert_eq!(get(&rows(diff), "differing_leaves"), "0");
            }
            let mut store = VariableStore::new();
            for (i, (name, elem, init)) in [
                ("int", ElemType::Int, Value::Int(42)),
                ("int_from_str", ElemType::Int, Value::Int(7)),
                ("flt", ElemType::Float, Value::Float(1.5)),
                ("flt_whole", ElemType::Float, Value::Float(3.0)),
                ("str", ElemType::Str, Value::Str(b"hi".to_vec())),
            ]
            .into_iter()
            .enumerate()
            {
                let base = format!("redeclaration.{name}");
                assert_eq!(
                    int(get(&evidence, &format!("{base}.after.dim_count"))),
                    0,
                    "{name}"
                );
                assert_eq!(
                    int(get(&evidence, &format!("{base}.after.count"))),
                    1,
                    "{name}"
                );
                let r = VarRef::new(VarSpace::At, 1500 + i as u16);
                store.reset_declared(r, elem, &[], &init);
                let slot = store.slot(r).unwrap();
                assert_eq!(slot.ty, elem, "{name}");
                assert!(slot.dims.is_empty(), "{name}");
                assert_eq!(slot.to_values(), vec![init.clone()], "{name}");
            }
        }
    }

    #[test]
    fn sparse_shifts_match_full_rotations_after_writes_resize_and_restore() {
        let mut store = VariableStore::new();
        for (space, ty, zero, sample) in [
            (VarSpace::At, ElemType::Int, Value::Int(0), Value::Int(7)),
            (
                VarSpace::Dollar,
                ElemType::Str,
                Value::Str(vec![]),
                Value::Str(vec![42]),
            ),
            (
                VarSpace::At,
                ElemType::Float,
                Value::Float(0.0),
                Value::Float(0.25),
            ),
        ] {
            let var = VarRef::new(space, 1226);
            let mut expected = vec![zero.clone(); 401];
            store.declare(var, ty, &[401], &zero);
            for i in 0..240 {
                if i == 100 {
                    expected.resize(89, zero.clone());
                    store.resize_1d(var, 89).unwrap();
                }
                let n = expected.len();
                if i == 120 {
                    expected[n - 1] = sample.clone();
                    store.restore_elements(var, expected.clone()).unwrap();
                }
                if i % 3 == 0 {
                    let j = i * 23 % n;
                    expected[j] = sample.clone();
                    if i % 2 == 0 {
                        store.write(var, &[j as i64], &sample).unwrap();
                    } else {
                        store.write_owned(var, &[j as i64], sample.clone()).unwrap();
                    }
                }
                let pos = (i * 37 % (n + 10)).min(n - 1);
                let push = i % 4 != 1;
                if push {
                    expected[pos..].rotate_right(1);
                    expected[pos] = zero.clone();
                } else {
                    expected[pos..].rotate_left(1);
                    expected[n - 1] = zero.clone();
                }
                let before = store.generation();
                store.shift_1d(var, pos, push).unwrap();
                assert_eq!(store.generation(), before + 1);
                assert_eq!(store.slot(var).unwrap().to_values(), expected);
            }
        }
    }

    #[test]
    fn skipped_counter_matches_sequential_writes_and_generation() {
        let mut store = VariableStore::new();
        let counter = VarRef::new(VarSpace::At, 7);
        store.reset_scalar_int(counter, 99);
        let before = store.generation();
        assert!(!store.write_skipped_counter(counter, 0));
        assert_eq!(store.scalar_int(counter), Some(99));
        assert!(store.write_skipped_counter(counter, 76));
        assert_eq!(store.scalar_int(counter), Some(76));
        assert_eq!(store.generation(), before + 76);
        store.declare(counter, ElemType::Int, &[2], &Value::Int(5));
        let before = store.generation();
        assert!(!store.write_skipped_counter(counter, 76));
        assert_eq!(store.generation(), before);
        assert_eq!(store.array_int_1d(counter, 1), Some(5));
    }

    #[test]
    fn clear_rows_checks_all_shapes_before_writing_and_preserves_padding() {
        let mut store = VariableStore::new();
        let ids = [1, 2, 3, 4];
        let row = VarRef::new(VarSpace::At, 1);
        let flags = VarRef::new(VarSpace::At, 2);
        let ints = VarRef::new(VarSpace::At, 3);
        let strs = VarRef::new(VarSpace::Dollar, 4);
        store.declare(row, ElemType::Int, &[], &Value::Int(9));
        store.declare(flags, ElemType::Int, &[4], &Value::Int(9));
        store.declare(ints, ElemType::Int, &[4, 5], &Value::Int(9));
        store.declare(strs, ElemType::Str, &[3, 4], &Value::Str(vec![1]));
        let before = store.generation();
        assert!(!store.clear_rows(ids, 4, 2));
        assert!(!store.clear_rows(ids, 2, 4));
        assert!(!store.clear_rows([1, 2, 2, 4], 2, 2));
        assert_eq!(store.generation(), before);
        assert_eq!(store.scalar_int(row), Some(9));
        assert!(store.clear_rows(ids, 2, 2));
        assert_eq!(store.generation(), before + 8);
        assert_eq!(store.scalar_int(row), Some(2));
        for i in 0..3 {
            assert_eq!(
                store.array_int_1d(flags, i),
                Some(if i < 2 { 0 } else { 9 })
            );
            for j in 0..4 {
                let reset = i < 2 && (1..=2).contains(&j);
                assert_eq!(
                    store.read(ints, &[i, j]).unwrap(),
                    Value::Int(if reset { 0 } else { 9 })
                );
                assert_eq!(
                    store.read(strs, &[i, j]).unwrap(),
                    Value::Str(if reset { vec![] } else { vec![1] })
                );
            }
        }
    }

    #[test]
    fn descending_rows_match_nested_copy_and_preserve_unselected_columns() {
        let mut store = VariableStore::new();
        let [src, dst, col, a, b] =
            [1300, 1301, 1302, 1303, 1304].map(|i| VarRef::new(VarSpace::At, i));
        for id in [src, dst, col] {
            store.declare(id, ElemType::Int, &[], &Value::Int(-1));
        }
        for (id, width) in [(a, 3), (b, 5)] {
            store.declare(id, ElemType::Int, &[6, width], &Value::Int(-1));
            for i in 0..6 {
                store.fill_2d_row_int(id, i, 0, width, i as i64);
            }
        }
        let before = store.generation();
        let vars = [src, dst, col];
        assert!(!store.move_rows_down(&[b, a], vars, 4, 3, 1, 3));
        assert!(!store.move_rows_down(&[a, b], vars, 5, 3, 0, 3));
        assert!(!store.move_rows_down(&[a, b], vars, 1, 3, 0, 3));
        assert_eq!(store.generation(), before);
        assert!(store.move_rows_down(&[a, b], vars, 4, 3, 0, 3));
        assert_eq!(store.generation() - before, 3 * (2 + 3 * 3));
        assert_eq!(
            vars.map(|v| store.scalar_int(v)),
            [Some(2), Some(3), Some(2)]
        );
        for i in 0..6 {
            for j in 0..3 {
                for var in [a, b] {
                    assert_eq!(
                        store.array_int_2d(var, i, j),
                        Some(if i >= 3 { i - 1 } else { i })
                    );
                }
            }
            assert_eq!(store.array_int_2d(b, i, 3), Some(i));
            assert_eq!(store.array_int_2d(b, i, 4), Some(i));
        }
    }

    #[test]
    fn row_transfer_checks_both_shapes_and_skips_column_zero() {
        let mut store = VariableStore::new();
        for (space, ty, value, blank) in [
            (VarSpace::At, ElemType::Int, Value::Int(42), Value::Int(0)),
            (
                VarSpace::Dollar,
                ElemType::Str,
                Value::Str(b"ab".to_vec()),
                Value::Str(vec![]),
            ),
        ] {
            let src = VarRef::new(space, 1300);
            let dst = VarRef::new(space, 1301);
            store.declare(src, ty, &[2, 9], &value);
            store.declare(dst, ty, &[1, 10], &blank);
            let before = store.generation();
            assert!(!store.transfer_row(src, 1, dst, 0, 9));
            assert!(!store.transfer_row(src, 2, dst, 0, 8));
            assert!(!store.transfer_row(src, 1, dst, 1, 8));
            assert_eq!(store.generation(), before);
            assert!(store.transfer_row(src, 1, dst, 0, 8));
            assert_eq!(store.generation(), before + 8);
            for i in 0..10 {
                let expected = if (1..=8).contains(&i) { &value } else { &blank };
                assert_eq!(&store.read(dst, &[0, i]).unwrap(), expected);
            }
        }
    }

    #[test]
    fn row_window_stops_at_row_end_and_rechecks_storage_after_restore() {
        let mut store = VariableStore::new();
        let r = VarRef::new(VarSpace::At, 1300);
        store.declare(r, ElemType::Int, &[2, 3], &Value::Int(0));
        store
            .restore_elements(r, (1..=6).map(Value::Int).collect())
            .unwrap();
        let generation = store.generation();
        assert_eq!(store.int_row_window::<3>(r, 0, 1), None);
        assert_eq!(store.int_row_window::<2>(r, 0, 1), Some([2, 3]));
        assert_eq!(store.int_row_window::<3>(r, 1, 0), Some([4, 5, 6]));
        assert_eq!(store.int_row_window::<3>(r, -1, 0), None);
        assert_eq!(store.int_row_window::<3>(r, 2, 0), None);
        assert_eq!(store.int_row_window::<3>(r, 0, usize::MAX), None);
        assert_eq!(store.generation(), generation);
        store.restore_elements(r, vec![Value::Int(7); 6]).unwrap();
        assert_eq!(store.int_row_window::<2>(r, 1, 2), None);
        assert_eq!(store.int_row_window::<2>(r, 1, 1), Some([7, 7]));
        store.declare(r, ElemType::Int, &[6], &Value::Int(9));
        assert_eq!(store.int_row_window::<2>(r, 0, 0), None);
        store.reset_scalar_int(r, 1);
        assert_eq!(store.int_row_window::<2>(r, 0, 0), None);
    }

    #[test]
    fn bulk_array_fill_respects_bounds_and_invalidates_search_index() {
        let mut store = VariableStore::new();
        let a1 = VarRef::new(VarSpace::At, 1300);
        let a2 = VarRef::new(VarSpace::At, 1301);
        let s2 = VarRef::new(VarSpace::Dollar, 1302);
        store.declare(a1, ElemType::Int, &[20], &Value::Int(7));
        store.declare(a2, ElemType::Int, &[4, 8], &Value::Int(9));
        store.declare(s2, ElemType::Str, &[3, 6], &Value::Str(b"keep".to_vec()));

        for _ in 0..5 {
            assert_eq!(store.search_1d_int(a1, 0, 7), Some(Some(0)));
        }
        assert!(store.fill_1d_int(a1, 1, 18, 0));
        assert_eq!(store.array_int_1d(a1, 0), Some(7));
        assert_eq!(store.array_int_1d(a1, 1), Some(0));
        assert_eq!(store.array_int_1d(a1, 18), Some(0));
        assert_eq!(store.array_int_1d(a1, 19), Some(7));
        assert_eq!(store.search_1d_int(a1, 1, 7), Some(Some(19)));
        assert!(!store.fill_1d_int(a1, 15, 6, 0));

        assert!(store.fill_2d_row_int(a2, 2, 1, 6, 0));
        assert_eq!(store.array_int_2d(a2, 2, 0), Some(9));
        assert_eq!(store.array_int_2d(a2, 2, 1), Some(0));
        assert_eq!(store.array_int_2d(a2, 2, 6), Some(0));
        assert_eq!(store.array_int_2d(a2, 2, 7), Some(9));
        assert!(!store.fill_2d_row_int(a2, 4, 0, 1, 0));

        assert!(store.fill_2d_row_str(s2, 1, 1, 4, b""));
        assert_eq!(
            store.read(s2, &[1, 0]).unwrap(),
            Value::Str(b"keep".to_vec())
        );
        assert_eq!(store.read(s2, &[1, 1]).unwrap(), Value::Str(Vec::new()));
        assert_eq!(store.read(s2, &[1, 4]).unwrap(), Value::Str(Vec::new()));
        assert_eq!(
            store.read(s2, &[1, 5]).unwrap(),
            Value::Str(b"keep".to_vec())
        );
    }
}
