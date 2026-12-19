use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::value::Value;
use yu_model::value::VarSpace;

use super::note_read;
use crate::Vm;
use crate::extensions::State;
use crate::extensions::sysvar::dynamic_slot_index;
use crate::extensions::sysvar::param_index;
use crate::vm::ExecState;

pub(crate) fn read_pint(
    frames: &[super::super::super::gosub::GosubFrame],
    _st: &ExecState,
    name: &str,
    indices: &[i64],
) -> Result<Value, yu_diag::Diag> {
    let n = param_index(indices)?;
    let frame = frames.last();

    match name {
        "_PINT" => Ok(frame.and_then(|f| f.args_int[n].clone()).unwrap_or(Value::Int(0))),
        "_PFLT" => Ok(Value::Float(
            frame
                .and_then(|f| f.args_flt[n].as_ref())
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0),
        )),
        _ => Ok(frame
            .and_then(|f| f.args_str[n].clone())
            .unwrap_or_else(|| Value::Str(Vec::new()))),
    }
}
pub(crate) fn read_rint(
    frames: &[super::super::super::gosub::GosubFrame],
    _st: &ExecState,
    name: &str,
    indices: &[i64],
) -> Result<Value, yu_diag::Diag> {
    let n = param_index(indices)?;
    let frame = frames.last();

    match name {
        "_RINT" => Ok(frame.and_then(|f| f.ret_int[n].clone()).unwrap_or(Value::Int(0))),
        "_RFLT" => Ok(Value::Float(
            frame
                .and_then(|f| f.ret_flt[n].as_ref())
                .and_then(|v| v.as_f64())
                .unwrap_or(0.0),
        )),
        _ => Ok(frame
            .and_then(|f| f.ret_str[n].clone())
            .unwrap_or_else(|| Value::Str(Vec::new()))),
    }
}
pub(crate) fn read_int(vm: &Vm, state: &State, indices: &[i64]) -> Result<Value, yu_diag::Diag> {
    let Some((slot, index)) = dynamic_slot_index(indices)? else {
        note_read(
            state,
            diag::verbose(
                code::rt::VAR_TYPE,
                Boundary::Script,
                "_INT missing the slot index: treated as 0 (official missing-argument behavior not evidenced)",
            ),
        );
        return Ok(Value::Int(0));
    };
    let Ok(slot) = u16::try_from(slot) else {
        note_read(
            state,
            diag::verbose(
                code::rt::VAR_TYPE,
                Boundary::Script,
                format!(
                    "_INT slot {slot} exceeds the variable id width 0..={}: treated as 0",
                    u16::MAX
                ),
            ),
        );
        return Ok(Value::Int(0));
    };
    let Some(var) = vm.store().find_by_id(slot, VarSpace::At) else {
        note_read(
            state,
            diag::verbose(
                code::rt::VAR_UNDECLARED,
                Boundary::Script,
                format!("_INT slot {slot} is not declared: treated as 0"),
            ),
        );
        return Ok(Value::Int(0));
    };
    let scalar = vm.store().slot(var).map(|s| s.dims.is_empty()).unwrap_or(true);
    let read_index: &[i64] = if scalar {
        if index != 0 {
            note_read(
                state,
                diag::verbose(
                    code::rt::VAR_SHAPE,
                    Boundary::Script,
                    format!(
                        "_INT {} is a scalar; element index {index} out of bounds: treated as 0",
                        var.display()
                    ),
                ),
            );
            return Ok(Value::Int(0));
        }
        &[]
    } else {
        core::slice::from_ref(&index)
    };
    match vm.store().read(var, read_index) {
        Ok(Value::Int(v)) => Ok(Value::Int(v)),
        Ok(Value::Float(f)) => {
            note_read(
                state,
                diag::recoverable(
                    code::rt::VAR_TYPE,
                    Boundary::Script,
                    format!(
                        "_INT {} is a float slot; currently read as a truncated int (official float-slot read semantics not evidenced)",
                        var.display()
                    ),
                ),
            );
            Ok(Value::Int(Value::Float(f).to_int_lossy()))
        }
        Ok(other) => {
            note_read(
                state,
                diag::recoverable(
                    code::rt::VAR_TYPE,
                    Boundary::Script,
                    format!("_INT {} read back {}; treated as 0", var.display(), other.type_name()),
                ),
            );
            Ok(Value::Int(0))
        }
        Err(d) => {
            note_read(state, d);
            Ok(Value::Int(0))
        }
    }
}
