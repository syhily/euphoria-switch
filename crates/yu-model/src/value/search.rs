use crate::value::Value;
use crate::value::coerce::SlotData;
use crate::value::store::VariableStore;
use crate::value::var_ref::ElemType;
use crate::value::var_ref::VarRef;
use crate::value::var_ref::VarSpace;

pub(crate) const STR_SEARCH_CACHE_CAP: usize = 2048;

#[derive(Debug, Clone)]
pub(crate) struct StrSearchBucket {
    pub hash: u64,
    pub write_seq: u64,
    pub valid: bool,
    pub space: VarSpace,
    pub id: u16,
    pub start: usize,
    pub needle: Vec<u8>,
    pub result: Option<usize>,
}

impl Default for StrSearchBucket {
    fn default() -> Self {
        Self {
            hash: 0,
            write_seq: 0,
            valid: false,
            space: VarSpace::At,
            id: 0,
            start: 0,
            needle: Vec::new(),
            result: None,
        }
    }
}

#[inline]
fn needle_hash(space: VarSpace, id: u16, start: usize, needle: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in [space.prefix(), (id & 0xff) as u8, (id >> 8) as u8]
        .into_iter()
        .chain((start as u64).to_le_bytes())
        .chain(needle.iter().copied())
    {
        h ^= u64::from(byte);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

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
        let slice = values.get(start..)?;
        let write_seq = slot.write_seq;
        let hash = needle_hash(r.space, r.id, start, needle);
        let bucket_idx = usize::try_from(hash & (STR_SEARCH_CACHE_CAP as u64 - 1)).unwrap_or(0);
        if let Ok(cache) = self.str_search_cache.try_borrow()
            && let Some(entry) = cache.get(bucket_idx)
            && entry.valid
            && entry.hash == hash
            && entry.write_seq == write_seq
            && entry.space == r.space
            && entry.id == r.id
            && entry.start == start
            && entry.needle.as_slice() == needle
        {
            return Some(entry.result);
        }
        let result = slice
            .iter()
            .position(|value| value.as_slice() == needle)
            .map(|offset| start + offset);
        if let Ok(mut cache) = self.str_search_cache.try_borrow_mut()
            && let Some(entry) = cache.get_mut(bucket_idx)
        {
            entry.hash = hash;
            entry.write_seq = write_seq;
            entry.space = r.space;
            entry.id = r.id;
            entry.start = start;
            entry.needle.clear();
            entry.needle.extend_from_slice(needle);
            entry.result = result;
            entry.valid = true;
        }
        Some(result)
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
