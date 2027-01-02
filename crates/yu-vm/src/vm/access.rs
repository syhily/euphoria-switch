mod runtime;
mod text;

use yu_model::value::Value;
use yu_model::value::VariableStore;

use crate::task::Scheduler;
use crate::vm::TableSet;
use crate::vm::Vm;

impl Vm {
    pub fn tables(&self) -> &TableSet {
        &self.tables
    }

    pub(crate) fn scheduler(&self) -> &Scheduler {
        &self.scheduler
    }

    pub fn store(&self) -> &VariableStore {
        &self.store
    }

    pub fn write_variable(
        &mut self,
        var: yu_model::value::VarRef,
        indices: &[i64],
        value: &Value,
    ) -> Result<(), yu_diag::Diag> {
        self.store.write(var, indices, value)
    }

    pub fn declare_variable(
        &mut self,
        var: yu_model::value::VarRef,
        ty: yu_model::value::ElemType,
        dims: &[usize],
        init: &Value,
    ) {
        self.store.declare(var, ty, dims, init);
    }

    #[must_use]
    pub fn live_tasks(&self) -> usize {
        self.scheduler.live_tasks()
    }

    pub fn engine_version(&self) -> u32 {
        self.tables.boot.yscm.version
    }

    pub fn sysvars(&self) -> &yu_model::sysvar_abi::SysVarTable {
        &self.tables.boot.sysvars
    }

    pub(crate) fn sysvar_kind(&self, id: u16) -> Option<crate::sysvar::SysvarKind> {
        self.plans.sysvar_kinds.get(usize::from(id)).copied()
    }
}
