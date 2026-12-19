use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::value::ElemType;
use yu_model::value::Value;
use yu_model::value::VarRef;

use crate::vm::Vm;

impl Vm {
    pub(crate) fn var_snapshot(&self, var: VarRef) -> Option<yu_model::event::VarSnapshot> {
        let slot = self.store.slot(var)?;
        Some(yu_model::event::VarSnapshot {
            ty: slot.ty,
            dims: slot.dims.iter().map(|&d| d as u32).collect(),
            data: slot.to_values(),
        })
    }

    pub(crate) fn var_snapshot_at(
        &self,
        var: VarRef,
        indices: &[i64],
        value: &Value,
    ) -> Option<yu_model::event::VarSnapshot> {
        if indices.is_empty() {
            return self.var_snapshot(var);
        }
        let slot = self.store.slot(var)?;
        if indices.len() != slot.dims.len() {
            return None;
        }
        Some(yu_model::event::VarSnapshot {
            ty: slot.ty,
            dims: Vec::new(),
            data: vec![value.clone()],
        })
    }

    pub(crate) fn globals_of_group(&self, ty: ElemType, group: u8) -> Vec<(u16, yu_model::event::VarSnapshot)> {
        self.globals_restore
            .iter()
            .filter(|g| g.group == group && g.ty == ty)
            .filter_map(|g| {
                let var = g.var;
                self.var_snapshot(var).map(|snap| (var.id, snap))
            })
            .collect()
    }

    pub(crate) fn restore_snapshot(
        &mut self,
        var: VarRef,
        indices: &[i64],
        snap: &yu_model::event::VarSnapshot,
    ) -> Result<(), yu_diag::Diag> {
        let Some((ty, dims)) = self.var_shape(var) else {
            return Err(diag::recoverable(
                code::rt::VAR_UNDECLARED,
                Boundary::Script,
                format!(
                    "LOAD target not declared: {} (manual: the script must declare the same-typed variable before loading)",
                    var.display()
                ),
            ));
        };
        if !indices.is_empty() {
            if indices.len() != dims.len() {
                return Err(diag::recoverable(
                    code::rt::VAR_SHAPE,
                    Boundary::Script,
                    format!(
                        "LOAD target {} got {} indices for a {}-dimensional variable (partial-index restore is not evidenced)",
                        var.display(),
                        indices.len(),
                        dims.len()
                    ),
                ));
            }
            if ty != snap.ty || !snap.dims.is_empty() || snap.data.len() != 1 {
                return Err(diag::recoverable(
                    code::rt::VAR_SHAPE,
                    Boundary::Script,
                    format!(
                        "LOAD element block type/shape mismatch: target {} = {} (indices {indices:?}),\
                         block = {}{:?}[{} elements] (manual load.html)",
                        var.display(),
                        ty.as_str(),
                        snap.ty.as_str(),
                        snap.dims,
                        snap.data.len()
                    ),
                ));
            }
            return self.store.write(var, indices, &snap.data[0]);
        }
        let dims_match = dims.len() == snap.dims.len() && dims.iter().zip(&snap.dims).all(|(&a, &b)| a as u32 == b);
        if ty != snap.ty || !dims_match {
            return Err(diag::recoverable(
                code::rt::VAR_SHAPE,
                Boundary::Script,
                format!(
                    "LOAD type/dimension mismatch: target {} = {}{:?}, block = {}{:?} (manual load.html)",
                    var.display(),
                    ty.as_str(),
                    dims,
                    snap.ty.as_str(),
                    snap.dims
                ),
            ));
        }
        self.store.restore_elements(var, snap.data.clone())
    }
}
