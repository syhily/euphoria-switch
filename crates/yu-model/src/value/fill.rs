use crate::value::SlotData;
use crate::value::VarSlot;
use crate::value::store::DENSE_CAP;
use crate::value::store::VariableStore;
use crate::value::store::dense_index;
use crate::value::var_ref::ElemType;
use crate::value::var_ref::VarRef;

impl VariableStore {
    fn fill_1d_int_with(
        &mut self,
        r: VarRef,
        start: usize,
        count: usize,
        fill: impl FnOnce(&mut VarSlot, usize, usize),
    ) -> bool {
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
        fill(slot, start, end);
        slot.note_write(end);
        self.bump(r);
        true
    }

    fn fill_2d_row_int_with(
        &mut self,
        r: VarRef,
        row: usize,
        start: usize,
        count: usize,
        fill: impl FnOnce(&mut VarSlot, usize, usize),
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
        fill(slot, base + start, base + end);
        self.bump(r);
        true
    }

    pub fn fill_1d_int(&mut self, r: VarRef, start: usize, count: usize, value: i64) -> bool {
        self.fill_1d_int_with(r, start, count, |slot, start, end| {
            slot.fill_int_range(start, end, value)
        })
    }

    pub fn fill_1d_int_affine(&mut self, r: VarRef, start: usize, count: usize, slope: i64, intercept: i64) -> bool {
        self.fill_1d_int_with(r, start, count, |slot, start, end| {
            slot.fill_int_affine_range(start, end, slope, intercept)
        })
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
        self.bump(r);
        true
    }

    pub fn fill_2d_row_int(&mut self, r: VarRef, row: usize, start: usize, count: usize, value: i64) -> bool {
        self.fill_2d_row_int_with(r, row, start, count, |slot, start, end| {
            slot.fill_int_range(start, end, value)
        })
    }

    pub fn fill_2d_row_int_affine(
        &mut self,
        r: VarRef,
        row: usize,
        start: usize,
        count: usize,
        slope: i64,
        intercept: i64,
    ) -> bool {
        self.fill_2d_row_int_with(r, row, start, count, |slot, start, end| {
            slot.fill_int_affine_range(start, end, slope, intercept)
        })
    }

    pub fn fill_2d_row_str(&mut self, r: VarRef, row: usize, start: usize, count: usize, bytes: &[u8]) -> bool {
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
        self.bump(r);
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
        self.bump(r);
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
            self.bump(dst);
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
        self.bump(dst);
        true
    }
}
