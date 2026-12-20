use crate::value::Value;
use crate::value::coerce::SlotData;
use crate::value::store::VariableStore;
use crate::value::var_ref::ElemType;
use crate::value::var_ref::VarRef;

impl VariableStore {
    #[inline]
    pub fn search_1d_int(&self, r: VarRef, start: usize, needle: i64) -> Option<Option<usize>> {
        let slot = self.cell(r)?;
        if slot.dims.len() != 1 || slot.ty != ElemType::Int {
            return None;
        }
        let SlotData::Int(values) = &slot.storage else {
            return None;
        };
        Some(
            values
                .get(start..)?
                .iter()
                .position(|&value| value == needle)
                .map(|offset| start + offset),
        )
    }

    #[inline]
    pub fn search_1d_str(&self, r: VarRef, start: usize, needle: &[u8]) -> Option<Option<usize>> {
        let slot = self.cell(r)?;
        if slot.dims.len() != 1 || slot.ty != ElemType::Str {
            return None;
        }
        let SlotData::Str(values) = &slot.storage else {
            return None;
        };
        Some(
            values
                .get(start..)?
                .iter()
                .position(|value| value.as_slice() == needle)
                .map(|offset| start + offset),
        )
    }

    pub fn search_1d(&self, r: VarRef, start: usize, needle: &Value, ty: ElemType) -> Option<usize> {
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
