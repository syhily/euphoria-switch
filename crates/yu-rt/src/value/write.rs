use super::*;
impl VariableStore {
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

    #[cfg(yu_aot)]
    pub fn write_skipped_counter(&mut self, r: VarRef, skipped: usize) -> bool {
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

    #[cfg(yu_aot)]
    pub fn clear_rows(&mut self, ids: [u16; 4], rows: usize, cols: usize) -> bool {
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

    pub fn transfer_row(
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

    pub fn write(
        &mut self,
        r: VarRef,
        indices: &[i64],
        value: &Value,
    ) -> Result<(), yu_diag::Diag> {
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

    pub fn write_owned(
        &mut self,
        r: VarRef,
        indices: &[i64],
        value: Value,
    ) -> Result<(), yu_diag::Diag> {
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

    pub fn restore_elements(&mut self, r: VarRef, data: Vec<Value>) -> Result<(), yu_diag::Diag> {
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

    pub(crate) fn push_store_row(&self, var: VarRef, slot: &VarSlot, out: &mut String) {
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
}
