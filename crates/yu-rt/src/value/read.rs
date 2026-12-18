use super::*;
impl VariableStore {
    #[inline]
    pub(crate) fn cell(&self, r: VarRef) -> Option<&VarSlot> {
        let index = usize::from(r.id);
        if index >= DENSE_CAP {
            return self.overflow.get(&(r.space, r.id));
        }
        self.dense[dense_index(r.space)]
            .get(index)
            .and_then(Option::as_ref)
    }

    #[inline]
    pub(crate) fn cell_mut(&mut self, r: VarRef) -> Option<&mut VarSlot> {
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

    #[cfg(yu_aot)]
    #[inline]
    pub fn int_row_window<const N: usize>(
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

    pub(crate) fn flat_offset(
        partial_index: bool,
        r: VarRef,
        dims: &[usize],
        indices: &[i64],
    ) -> Result<usize, yu_diag::Diag> {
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

    pub fn read(&self, r: VarRef, indices: &[i64]) -> Result<Value, yu_diag::Diag> {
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

    pub fn read_str(&self, r: VarRef, indices: &[i64]) -> Result<Option<&[u8]>, yu_diag::Diag> {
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

    pub fn shape(&self, r: VarRef) -> Option<(ElemType, &[usize])> {
        self.cell(r).map(|s| (s.ty, s.dims.as_slice()))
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
}
