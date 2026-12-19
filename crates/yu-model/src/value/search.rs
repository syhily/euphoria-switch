use crate::value::Value;
use crate::value::coerce::SlotData;
use crate::value::store::VariableStore;
use crate::value::var_ref::ElemType;
use crate::value::var_ref::VarRef;

impl VariableStore {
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
    pub fn search_1d_str(&mut self, r: VarRef, start: usize, needle: &[u8]) -> Option<Option<usize>> {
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

    pub fn search_1d(&mut self, r: VarRef, start: usize, needle: &Value, ty: ElemType) -> Option<usize> {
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
}
