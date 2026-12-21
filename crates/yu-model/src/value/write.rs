use yu_diag::Boundary;

use crate::code;
use crate::diag;
use crate::value::Value;
use crate::value::coerce::SlotData;
use crate::value::coerce::coerce_float;
use crate::value::coerce::coerce_int;
use crate::value::coerce::coerce_str_owned;
use crate::value::store::VariableStore;
use crate::value::store::int_compound_op;
use crate::value::var_ref::ElemType;
use crate::value::var_ref::VarRef;
use crate::value::var_slot::VarSlot;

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
        self.bump(r);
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
    pub fn write_array_1d_int_op(&mut self, r: VarRef, idx: i64, op: u8, rhs: i64) -> bool {
        let Some(slot) = self.cell_mut(r) else {
            return false;
        };
        if slot.ty != ElemType::Int {
            return false;
        }
        let [dim] = slot.dims.as_slice() else {
            return false;
        };
        let u = idx as usize;
        if idx < 0 || u >= *dim {
            return false;
        }
        let SlotData::Int(values) = &mut slot.storage else {
            return false;
        };
        let Some(cell) = values.get_mut(u) else {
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
        slot.note_write(u + 1);
        self.bump(r);
        true
    }

    #[inline]
    pub fn write_array_2d_int_op(&mut self, r: VarRef, i0: i64, i1: i64, op: u8, rhs: i64) -> bool {
        let Some(slot) = self.cell_mut(r) else {
            return false;
        };
        if slot.ty != ElemType::Int {
            return false;
        }
        let [d0, d1] = slot.dims.as_slice() else {
            return false;
        };
        let (u0, u1) = (i0 as usize, i1 as usize);
        if i0 < 0 || i1 < 0 || u0 >= *d0 || u1 >= *d1 {
            return false;
        }
        let flat = u0 * *d1 + u1;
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
        self.bump(r);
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
        self.bump(r);
        true
    }

    pub fn write_int_op(&mut self, r: VarRef, indices: &[i64], op: u8, rhs: i64) -> bool {
        if indices.is_empty() && self.write_scalar_int_op(r, op, rhs) {
            return true;
        }
        self.write_array_int_op(r, indices, op, rhs)
    }

    pub fn write(&mut self, r: VarRef, indices: &[i64], value: &Value) -> Result<(), yu_diag::Diag> {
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
            self.bump(r);
            return Ok(());
        }
        let flat = Self::flat_offset(r, &slot.dims, indices)?;
        slot.set_value(flat, value);
        slot.note_write(flat + 1);
        self.bump(r);
        Ok(())
    }

    #[inline]
    pub fn write_array_str(&mut self, r: VarRef, indices: &[i64], bytes: &[u8]) -> Result<(), yu_diag::Diag> {
        if let Some(slot) = self.cell_mut(r)
            && slot.ty == ElemType::Str
            && slot.dims.len() == indices.len()
            && !(slot.is_scalar() && indices.is_empty())
            && let Ok(flat) = Self::flat_offset(r, &slot.dims, indices)
            && let SlotData::Str(values) = &mut slot.storage
            && let Some(cell) = values.get_mut(flat)
        {
            cell.clear();
            cell.extend_from_slice(bytes);
            slot.note_write(flat + 1);
            self.bump(r);
            return Ok(());
        }
        self.write(r, indices, &Value::Str(bytes.to_vec()))
    }

    pub fn write_owned(&mut self, r: VarRef, indices: &[i64], value: Value) -> Result<(), yu_diag::Diag> {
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
            self.bump(r);
            return Ok(());
        }
        let flat = Self::flat_offset(r, &slot.dims, indices)?;
        slot.set_value_owned(flat, value);
        slot.note_write(flat + 1);
        self.bump(r);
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
        self.bump(r);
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
