use crate::value::ElemType;
use crate::value::VarRef;
use crate::vm::Vm;
use crate::vm::VmError;
impl Vm {
    pub(crate) fn resize_1d(&mut self, var: VarRef, _ty: ElemType, new_len: usize) -> Result<(), VmError> {
        if new_len == 0 {
            self.store.resize_1d(var, 0)?;
            return Ok(());
        }
        self.store.resize_1d(var, new_len)?;
        Ok(())
    }

    pub(crate) fn shift_1d(&mut self, var: VarRef, pos: usize, push: bool) -> Result<(), VmError> {
        self.store.shift_1d(var, pos, push)?;
        Ok(())
    }
}
