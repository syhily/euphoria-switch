use yu_diag::Boundary;

use crate::code;
use crate::diag;
use crate::value::Value;
use crate::value::VarRef;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;
impl Vm {
    pub(crate) fn read_string_var<'a>(
        &'a mut self,
        st: &ExecState,
        var: VarRef,
        indices: &[i64],
        query: &str,
    ) -> Result<std::borrow::Cow<'a, [u8]>, VmError> {
        let canon = self.canonical_var(var);
        if canon.id >= self.sys_count {
            if let Some(bytes) = self.store.read_str(canon, indices)? {
                return Ok(std::borrow::Cow::Borrowed(bytes));
            }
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

    pub(crate) fn read_lvalue(&self, lval: &crate::expr::LValue) -> Result<Value, yu_diag::Diag> {
        self.store.read(lval.var, &lval.indices)
    }

    pub(crate) fn restore_globals(&mut self, st: &ExecState, masks: &[u8; 3]) -> Result<(), VmError> {
        let _ = st;

        let key = usize::from(masks[0]) | (usize::from(masks[1]) << 4) | (usize::from(masks[2]) << 8);
        let generation = self.store.generation();
        if self
            .last_global_restore
            .get(key)
            .copied()
            .flatten()
            .is_some_and(|last| last == generation)
        {
            self.restore_skips = self.restore_skips.saturating_add(1);
            return Ok(());
        }
        let mut rows = 0u64;

        for g in &self.globals_restore {
            if (1..=4).contains(&g.group) {
                let bit = 1u8 << (g.group - 1);
                if masks[g.family] & bit == 0 {
                    continue;
                }
            }
            rows += 1;

            self.store.reset_declared(g.var, g.ty, &g.dims, &g.init);
        }
        self.restore_rows = self.restore_rows.saturating_add(rows);
        if let Some(slot) = self.last_global_restore.get_mut(key) {
            *slot = Some(self.store.generation());
        }
        Ok(())
    }
}
