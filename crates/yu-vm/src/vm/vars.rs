use yu_diag::Boundary;
use yu_diag::Diag;
use yu_model::code;
use yu_model::diag;
use yu_model::expr::VarAccess;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;

use crate::vm::ExecState;
use crate::vm::Vm;

pub(super) struct VmAccess<'a> {
    pub(super) vm: &'a Vm,
    pub(super) st: &'a ExecState,
}

impl VarAccess for VmAccess<'_> {
    fn read(&mut self, var: VarRef, indices: &[i64]) -> Result<Value, Diag> {
        let dollar_at = var.space == VarSpace::LegacyStr && self.vm.script_is_v2(self.st.script_id);
        let var = if var.space.is_legacy() {
            self.vm.canonical_var(var)
        } else {
            var
        };
        if matches!(var.space, VarSpace::Other(_)) {
            return Err(diag::unimplemented(
                code::rt::EXPR_UNSUPPORTED,
                Boundary::Script,
                format!(
                    "variable space prefix {:#04x} ({}) not evidenced: the manual defines only `@`/`$` (DIV-RT-017)",
                    var.space.prefix(),
                    var.display()
                ),
            ));
        }

        let value = if var.id < self.vm.sys_count {
            crate::sysvar::read(self.vm, self.st, var, indices)?
        } else {
            self.vm.store.read(var, indices)?
        };
        if dollar_at {
            Ok(Value::Str(value.to_event_repr().into_bytes()))
        } else {
            Ok(value)
        }
    }

    fn read_scalar_int(&mut self, var: VarRef) -> Result<Option<i64>, Diag> {
        if var.space == VarSpace::LegacyStr && self.vm.script_is_v2(self.st.script_id) {
            return Ok(None);
        }
        let var = if var.space.is_legacy() {
            self.vm.canonical_var(var)
        } else {
            var
        };
        if matches!(var.space, VarSpace::Other(_)) {
            return Err(diag::unimplemented(
                code::rt::EXPR_UNSUPPORTED,
                Boundary::Script,
                format!(
                    "variable space prefix {:#04x} ({}) not evidenced: the manual defines only `@`/`$` (DIV-RT-017)",
                    var.space.prefix(),
                    var.display()
                ),
            ));
        }
        if var.id < self.vm.sys_count {
            return Ok(crate::sysvar::read(self.vm, self.st, var, &[])?.as_int());
        }
        Ok(self.vm.store.scalar_int(var))
    }
}
