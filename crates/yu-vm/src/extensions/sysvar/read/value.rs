use yu_diag::Boundary;

use crate::code;
use crate::diag;
use crate::extensions::State;
use crate::extensions::sysvar::dynamic_slot_index;
use crate::extensions::sysvar::read::note_read;
use crate::value::Value;
use crate::value::VarRef;
use crate::value::VarSpace;
use crate::vm::ExecState;
use crate::vm::Vm;
pub(crate) fn read_str(vm: &Vm, state: &State, st: &ExecState, indices: &[i64]) -> Result<Value, yu_diag::Diag> {
    let Some((slot, index)) = dynamic_slot_index(indices)? else {
        note_read(
            state,
            diag::verbose(
                code::rt::VAR_TYPE,
                Boundary::Script,
                "_STR missing the slot index: returns an empty string (official missing-argument behavior not evidenced)",
            ),
        );
        return Ok(Value::Str(Vec::new()));
    };
    let Ok(slot) = u16::try_from(slot) else {
        note_read(
            state,
            diag::verbose(
                code::rt::VAR_TYPE,
                Boundary::Script,
                format!(
                    "_STR slot {slot} exceeds the variable id width 0..={}: returns an empty string",
                    u16::MAX
                ),
            ),
        );
        return Ok(Value::Str(Vec::new()));
    };
    if slot < 1000 {
        const STRING_SYSVARS: &[&str] = &[
            "_ARGV",
            "_DROPFILE",
            "_PSTR",
            "_RSTR",
            "_TSTR",
            "_CHR",
            "_SYSTEM_PATH",
            "_SAVE_PATH",
            "_APPDATA_PATH",
            "_PERSONAL_PATH",
            "_PROJECT_PATH",
            "_TEXT",
            "_TEXT_FLAG",
        ];
        let Some(decl) = vm.sysvars().get(slot) else {
            note_read(
                state,
                diag::verbose(
                    code::rt::VAR_UNDECLARED,
                    Boundary::Script,
                    format!("_STR slot {slot} is not a declared system variable: returns an empty string"),
                ),
            );
            return Ok(Value::Str(Vec::new()));
        };
        if !STRING_SYSVARS.contains(&decl.name.as_str()) {
            note_read(
                state,
                diag::verbose(
                    code::rt::VAR_TYPE,
                    Boundary::Script,
                    format!(
                        "_STR system variable {} is not a string system variable: returns an empty string",
                        decl.name
                    ),
                ),
            );
            return Ok(Value::Str(Vec::new()));
        }
        let sysvar = VarRef::new(VarSpace::At, slot);
        return match crate::sysvar::read(vm, st, sysvar, &[index]) {
            Ok(Value::Str(bytes)) => Ok(Value::Str(bytes)),
            Ok(other) => {
                note_read(
                    state,
                    diag::recoverable(
                        code::rt::VAR_TYPE,
                        Boundary::Script,
                        format!(
                            "_STR system variable {} read back {}; treated as an empty string",
                            decl.name,
                            other.type_name()
                        ),
                    ),
                );
                Ok(Value::Str(Vec::new()))
            }
            Err(d) => {
                note_read(state, d);
                Ok(Value::Str(Vec::new()))
            }
        };
    }
    let Some(var) = vm.store().find_by_id(slot, VarSpace::Dollar) else {
        note_read(
            state,
            diag::verbose(
                code::rt::VAR_UNDECLARED,
                Boundary::Script,
                format!("_STR slot {slot} has no declared string variable: returns an empty string"),
            ),
        );
        return Ok(Value::Str(Vec::new()));
    };
    match vm.store().read(var, &[index]) {
        Ok(Value::Str(bytes)) => Ok(Value::Str(bytes)),
        Ok(other) => {
            note_read(
                state,
                diag::recoverable(
                    code::rt::VAR_TYPE,
                    Boundary::Script,
                    format!(
                        "_STR {} read back {}; treated as an empty string",
                        var.display(),
                        other.type_name()
                    ),
                ),
            );
            Ok(Value::Str(Vec::new()))
        }
        Err(d) => {
            note_read(state, d);
            Ok(Value::Str(Vec::new()))
        }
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
