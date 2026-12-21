use yu_diag::Boundary;

use crate::code;
use crate::diag;
use crate::value::SlotData;
use crate::value::Value;
use crate::value::coerce::ShiftEnd;
use crate::value::store::DENSE_CAP;
use crate::value::store::VariableStore;
use crate::value::store::dense_index;
use crate::value::var_ref::ElemType;
use crate::value::var_ref::VarRef;
use crate::value::var_slot::VarSlot;

impl VariableStore {
    #[inline]
    pub fn reset_scalar_int(&mut self, r: VarRef, value: i64) {
        if let Some(slot) = self.cell_mut(r)
            && slot.ty == ElemType::Int
            && slot.dims.is_empty()
            && let SlotData::ScalarInt(slot) = &mut slot.storage
        {
            *slot = value;
            self.bump(r);
            return;
        }
        self.declare(r, ElemType::Int, &[], &Value::Int(value));
    }

    #[inline]
    pub fn reset_scalar_float(&mut self, r: VarRef, value: f64) {
        if let Some(slot) = self.cell_mut(r)
            && slot.ty == ElemType::Float
            && slot.dims.is_empty()
            && let SlotData::Float(values) = &mut slot.storage
        {
            values[0] = value;
            self.bump(r);
            return;
        }
        self.declare(r, ElemType::Float, &[], &Value::Float(value));
    }

    #[inline]
    pub fn reset_scalar_str(&mut self, r: VarRef, bytes: &[u8]) {
        if let Some(slot) = self.cell_mut(r)
            && slot.ty == ElemType::Str
            && slot.dims.is_empty()
            && let SlotData::Str(values) = &mut slot.storage
        {
            let dst = &mut values[0];
            dst.clear();
            dst.extend_from_slice(bytes);
            self.bump(r);
            return;
        }
        self.declare(r, ElemType::Str, &[], &Value::Str(bytes.to_vec()));
    }

    #[inline]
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
    pub fn declare(&mut self, r: VarRef, ty: ElemType, dims: &[usize], init: &Value) {
        self.write_clock = self.write_clock.wrapping_add(1);
        let mut slot = VarSlot::new(ty, dims, init);
        slot.write_seq = self.write_clock;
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
        self.bump(r);
    }

    pub fn reset_declared(&mut self, r: VarRef, ty: ElemType, dims: &[usize], init: &Value) {
        if let Some(slot) = self.cell_mut(r)
            && slot.ty == ty
            && slot.dims.as_slice() == dims
        {
            slot.reset(init);
            slot.note_write(usize::MAX);
            self.bump(r);
            return;
        }
        self.declare(r, ty, dims, init);
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    #[inline]
    pub(super) fn bump(&mut self, r: VarRef) {
        self.generation = self.generation.wrapping_add(1);
        if self.fp_cache.is_some() {
            self.mark_dirty_fp(r);
        }
    }

    #[cold]
    #[inline(never)]
    fn mark_dirty_fp(&mut self, r: VarRef) {
        if let Some(cache) = self.fp_cache.as_mut() {
            cache.dirty.insert((r.space, r.id));
        }
    }

    pub fn enable_fingerprint_cache(&mut self) {
        if self.fp_cache.is_none() {
            self.fp_cache = Some(Box::new(crate::value::store::FingerprintCache {
                rows: rustc_hash::FxHashMap::default(),
                dirty: rustc_hash::FxHashSet::default(),
                fp: [0u8; 32],
                len: 0,
                initialized: false,
            }));
        }
    }

    pub(super) fn mark_dirty_id(&mut self, r: VarRef) {
        if let Some(cache) = self.fp_cache.as_mut() {
            cache.dirty.insert((r.space, r.id));
        }
    }

    pub fn resize_1d(&mut self, r: VarRef, new_len: usize) -> Result<(), yu_diag::Diag> {
        const MAX_ELEMS: usize = 1 << 26;
        if new_len > MAX_ELEMS {
            return Err(diag::fatal(
                code::rt::VAR_SHAPE,
                Boundary::Script,
                format!("DIMSIZE new length {new_len} exceeds the defensive cap {MAX_ELEMS} (malformed script)"),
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
        self.bump(r);
        Ok(())
    }

    pub fn shift_1d(&mut self, r: VarRef, pos: usize, push: bool) -> Result<(), yu_diag::Diag> {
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
        self.bump(r);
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
            self.bump(r);
        }
        removed
    }
}
