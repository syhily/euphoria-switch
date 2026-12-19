use crate::value::Value;
use crate::value::coerce::SearchIndex;
use crate::value::coerce::ShiftEnd;
use crate::value::coerce::SlotData;
use crate::value::coerce::coerce_float;
use crate::value::coerce::coerce_int;
use crate::value::coerce::coerce_str;
use crate::value::coerce::coerce_str_owned;
use crate::value::index::element_count;
use crate::value::var_ref::ElemType;

#[derive(Debug)]
pub struct VarSlot {
    pub ty: ElemType,
    pub dims: Vec<usize>,
    pub storage: SlotData,
    pub(super) shift_end: ShiftEnd,
    pub(super) search_hits: u16,
    pub(super) search_index: Option<Box<SearchIndex>>,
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
    pub(super) fn get_value(&self, flat: usize) -> Value {
        match &self.storage {
            SlotData::ScalarInt(v) => Value::Int(*v),
            SlotData::Int(v) => Value::Int(v[flat]),
            SlotData::Float(v) => Value::Float(v[flat]),
            SlotData::Str(v) => Value::Str(v[flat].clone()),
        }
    }

    #[inline]
    pub(super) fn set_value(&mut self, flat: usize, value: &Value) {
        match &mut self.storage {
            SlotData::ScalarInt(v) => *v = coerce_int(value),
            SlotData::Int(v) => v[flat] = coerce_int(value),
            SlotData::Float(v) => v[flat] = coerce_float(value),
            SlotData::Str(v) => v[flat] = coerce_str(value),
        }
    }

    #[inline]
    pub(super) fn set_value_owned(&mut self, flat: usize, value: Value) {
        match &mut self.storage {
            SlotData::ScalarInt(v) => *v = coerce_int(&value),
            SlotData::Int(v) => v[flat] = coerce_int(&value),
            SlotData::Float(v) => v[flat] = coerce_float(&value),
            SlotData::Str(v) => v[flat] = coerce_str_owned(value),
        }
    }

    pub(super) fn reset(&mut self, init: &Value) {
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

    pub(super) fn resize(&mut self, new_len: usize) {
        match &mut self.storage {
            SlotData::ScalarInt(_) => {}
            SlotData::Int(values) => values.resize(new_len, 0),
            SlotData::Float(values) => values.resize(new_len, 0.0),
            SlotData::Str(values) => values.resize_with(new_len, Vec::new),
        }
    }

    pub(super) fn shift(&mut self, pos: usize, capacity: usize, push: bool) {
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

    pub(super) fn fill_int_range(&mut self, start: usize, end: usize, value: i64) {
        if let SlotData::Int(values) = &mut self.storage {
            values[start..end].fill(value);
        }
    }

    pub(super) fn fill_str_range(&mut self, start: usize, end: usize, bytes: &[u8]) {
        if let SlotData::Str(values) = &mut self.storage {
            for value in &mut values[start..end] {
                value.clear();
                value.extend_from_slice(bytes);
            }
        }
    }

    #[inline]
    pub(super) fn note_write(&mut self, end: usize) {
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

    pub(super) fn invalidate_search(&mut self) {
        self.search_hits = 0;
        self.search_index = None;
    }

    pub(super) fn ensure_str_index(&mut self) -> Option<&rustc_hash::FxHashMap<Box<[u8]>, usize>> {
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
            let mut map = rustc_hash::FxHashMap::with_capacity_and_hasher(values.len(), Default::default());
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

    pub(super) fn ensure_int_index(&mut self) -> Option<&rustc_hash::FxHashMap<i64, usize>> {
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
            let mut map = rustc_hash::FxHashMap::with_capacity_and_hasher(values.len(), Default::default());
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
