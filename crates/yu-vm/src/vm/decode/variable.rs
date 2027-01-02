use yu_diag::Diag;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;

use crate::vm::ExecState;
use crate::vm::Vm;

impl Vm {
    pub(crate) fn read_var(&self, st: &ExecState, var: VarRef, indices: &[i64]) -> Result<Value, Diag> {
        if var.id < self.env.sys_count {
            return crate::sysvar::read(self, st, var, indices);
        }
        self.store.read(var, indices)
    }

    #[inline]
    pub(crate) fn canonical_var(&self, var: VarRef) -> VarRef {
        if !var.space.is_legacy() {
            return var;
        }

        let ty = if self.store.shape(VarRef::new(VarSpace::At, var.id)).is_some() {
            yu_model::value::ElemType::Int
        } else if self.store.shape(VarRef::new(VarSpace::Dollar, var.id)).is_some() {
            yu_model::value::ElemType::Str
        } else if var.id < self.env.sys_count {
            match self.sysvars().get(var.id).map(|d| d.value_type) {
                Some(3) => yu_model::value::ElemType::Str,
                Some(2) => yu_model::value::ElemType::Float,
                _ => yu_model::value::ElemType::Int,
            }
        } else {
            match var.space {
                VarSpace::LegacyStr => yu_model::value::ElemType::Str,
                _ => yu_model::value::ElemType::Int,
            }
        };
        VarRef::new(VarSpace::for_elem(ty), var.id)
    }

    #[inline]
    pub(crate) fn var_shape_into(
        &self,
        var: VarRef,
        out: &mut smallvec::SmallVec<[usize; 8]>,
    ) -> Option<yu_model::value::ElemType> {
        if var.id < self.env.sys_count {
            let d = self.sysvars().get(var.id)?;
            let ty = match d.value_type {
                2 => yu_model::value::ElemType::Float,
                3 => yu_model::value::ElemType::Str,
                _ => yu_model::value::ElemType::Int,
            };
            out.clear();
            out.extend(d.dims.iter().map(|&x| x as usize));
            return Some(ty);
        }
        let target = if var.space.is_legacy() {
            self.canonical_var(var)
        } else {
            var
        };
        let (ty, dims) = self.store.shape(target)?;
        out.clear();
        out.extend_from_slice(dims);
        Some(ty)
    }

    pub(crate) fn var_type(&self, var: VarRef) -> Option<yu_model::value::ElemType> {
        if var.id < self.env.sys_count {
            let d = self.sysvars().get(var.id)?;
            return Some(match d.value_type {
                2 => yu_model::value::ElemType::Float,
                3 => yu_model::value::ElemType::Str,
                _ => yu_model::value::ElemType::Int,
            });
        }
        let target = if var.space.is_legacy() {
            self.canonical_var(var)
        } else {
            var
        };
        self.store.shape(target).map(|(ty, _)| ty)
    }

    pub(crate) fn var_shape(&self, var: VarRef) -> Option<(yu_model::value::ElemType, Vec<usize>)> {
        let mut out: smallvec::SmallVec<[usize; 8]> = smallvec::SmallVec::new();
        let ty = self.var_shape_into(var, &mut out)?;
        Some((ty, out.into_vec()))
    }
}
