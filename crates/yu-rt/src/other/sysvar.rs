mod read;
pub(crate) use read::read;

use crate::other::State;
use crate::value::{Value, VarRef, VarSpace};
use crate::vm::{ExecState, Vm};
use crate::{code, diag};
use yu_diag::Boundary;

fn dynamic_slot_index(indices: &[i64]) -> Result<Option<(i64, i64)>, yu_diag::Diag> {
    match indices {
        [] => Ok(None),
        [slot] => Ok(Some((*slot, 0))),
        [slot, index] => Ok(Some((*slot, *index))),
        _ => Err(diag::unimplemented(
            code::rt::SYSVAR_UNIMPLEMENTED,
            Boundary::Script,
            format!(
                "_STR/_INT support 1..2 indices (slot[, element]); got {}",
                indices.len()
            ),
        )),
    }
}

fn param_index(indices: &[i64]) -> Result<usize, yu_diag::Diag> {
    let n = indices.first().copied().unwrap_or(1);
    if !(1..=16).contains(&n) {
        return Err(diag::fatal(
            code::rt::SYSVAR_UNIMPLEMENTED,
            Boundary::Script,
            format!("parameter number {n} outside 1..16 (manual wording)"),
        ));
    }
    Ok((n - 1) as usize)
}
