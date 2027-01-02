use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::value::Value;
use yu_model::value::VarRef;

use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;

impl Vm {
    pub(crate) fn read_string_var<'a>(
        &'a self,
        st: &ExecState,
        var: VarRef,
        indices: &[i64],
        query: &str,
    ) -> Result<std::borrow::Cow<'a, [u8]>, VmError> {
        let canon = self.canonical_var(var);
        if canon.id >= self.env.sys_count
            && let Some(bytes) = self.store.read_str(canon, indices)?
        {
            return Ok(std::borrow::Cow::Borrowed(bytes));
        }
        let idx: smallvec::SmallVec<[i64; 4]> = if indices.is_empty() {
            let rank = self.var_shape(var).map_or(0, |(_, dims)| dims.len());
            smallvec::smallvec![0; rank]
        } else {
            indices.iter().copied().collect()
        };
        match self.read_var(st, var, &idx)? {
            Value::Str(bytes) => Ok(std::borrow::Cow::Owned(bytes)),
            other => Err(diag::fatal(
                code::rt::VAR_TYPE,
                Boundary::Script,
                format!("VARINFO {query} needs a string variable; got {}", other.type_name()),
            )
            .into()),
        }
    }

    pub(crate) fn read_lvalue(&self, lval: &yu_model::expr::LValue) -> Result<Value, yu_diag::Diag> {
        self.store.read(lval.var, &lval.indices)
    }
}
