use crate::value::coerce::SlotData;
use crate::value::store::VariableStore;
use crate::value::store::dense_index;
use crate::value::var_ref::VarRef;
use crate::value::var_slot::VarSlot;

impl VariableStore {
    #[cfg(yu_aot)]
    pub fn clear_rows(&mut self, ids: [u16; 4], rows: usize, cols: usize) -> bool {
        if rows == 0 || cols == 0 {
            return false;
        }
        let [row, flags, ints, strs] = ids.map(usize::from);
        let [numbers, strings] = &mut self.dense;
        let Ok([Some(row), Some(flags), Some(ints)]) = numbers.get_disjoint_mut([row, flags, ints]) else {
            return false;
        };
        let Some(Some(strs)) = strings.get_mut(strs) else {
            return false;
        };
        let stride = |slot: &VarSlot| {
            let [height, width] = slot.dims.as_slice() else {
                return None;
            };
            (rows <= *height && cols < *width && height.checked_mul(*width)? == slot.len()).then_some(*width)
        };
        let (Some(i_stride), Some(s_stride)) = (stride(ints), stride(strs)) else {
            return false;
        };
        if !row.is_scalar() || !matches!(flags.dims.as_slice(), [len] if *len >= rows && *len == flags.len()) {
            return false;
        }
        let (SlotData::ScalarInt(counter), SlotData::Int(bits), SlotData::Int(nums), SlotData::Str(texts)) = (
            &mut row.storage,
            &mut flags.storage,
            &mut ints.storage,
            &mut strs.storage,
        ) else {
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
        self.mark_dirty_id(VarRef::new(crate::value::VarSpace::At, ids[0]));
        self.mark_dirty_id(VarRef::new(crate::value::VarSpace::At, ids[1]));
        self.mark_dirty_id(VarRef::new(crate::value::VarSpace::At, ids[2]));
        self.mark_dirty_id(VarRef::new(crate::value::VarSpace::Dollar, ids[3]));
        self.generation = self.generation.wrapping_add(4 * rows as u64);
        for (i, id) in ids.into_iter().enumerate() {
            let space = if i == 3 {
                crate::value::VarSpace::Dollar
            } else {
                crate::value::VarSpace::At
            };
            self.touch_slot_seq_after_rows_write(VarRef::new(space, id));
        }
        true
    }

    pub fn transfer_row(&mut self, src: VarRef, src_row: usize, dst: VarRef, dst_row: usize, count: usize) -> bool {
        let dst_ref = dst;
        self.mark_dirty_id(dst);
        if src.space != dst.space || count == 0 {
            return false;
        }
        let table = &mut self.dense[dense_index(src.space)];
        let Ok([src, dst]) = table.get_disjoint_mut([usize::from(src.id), usize::from(dst.id)]) else {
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
        self.generation = self.generation.wrapping_add(count as u64);
        self.touch_slot_seq_after_rows_write(dst_ref);
        true
    }

    #[cfg(yu_aot)]
    pub fn move_rows_down(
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
        if rows == 0 || count == 0 || arrays.is_empty() || indices.iter().any(|&id| self.scalar_int(id).is_none()) {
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
            let Some(slot) = self.cell_mut(id) else {
                return false;
            };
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
        }
        let writes = rows as u64 * (2 + (arrays.len() as u64 + 1) * count as u64);
        for &id in arrays {
            self.mark_dirty_id(id);
        }
        self.generation = self.generation.wrapping_add(writes - 3);
        for &id in arrays {
            self.touch_slot_seq_after_rows_write(id);
        }
        for (id, value) in indices.into_iter().zip([first, first + 1, end - 1]) {
            self.write_scalar_int_op(id, 0, value as i64);
        }
        true
    }

    pub fn copy_int_rows(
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
            let Some(slot) = self.cell_mut(var) else {
                return false;
            };
            let width = slot.dims[1];
            let SlotData::Int(values) = &mut slot.storage else {
                unreachable!()
            };
            values.copy_within(src * width + start..src * width + end, dst * width + start);
        }
        for &var in arrays {
            self.mark_dirty_id(var);
        }
        self.generation = self
            .generation
            .wrapping_add((count as u64).wrapping_mul(arrays.len() as u64 + 1) - 1);
        for &var in arrays {
            self.touch_slot_seq_after_rows_write(var);
        }
        self.write_scalar_int_op(column, 0, (end - 1) as i64)
    }

    fn touch_slot_seq_after_rows_write(&mut self, r: VarRef) {
        self.write_clock = self.write_clock.wrapping_add(1);
        let seq = self.write_clock;
        let index = usize::from(r.id);
        let slot = if index >= crate::value::store::DENSE_CAP {
            self.overflow.get_mut(&(r.space, r.id))
        } else {
            self.dense[dense_index(r.space)].get_mut(index).and_then(Option::as_mut)
        };
        if let Some(slot) = slot {
            slot.write_seq = seq;
        }
    }
}
