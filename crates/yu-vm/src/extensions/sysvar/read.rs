mod int;
use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;

use crate::Vm;
use crate::extensions::State;
use crate::extensions::sysvar::dynamic_slot_index;
use crate::extensions::sysvar::param_index;
use crate::vm::ExecState;

pub(crate) fn read(
    vm: &Vm,
    state: &State,
    st: &ExecState,
    var: VarRef,
    indices: &[i64],
) -> Option<Result<Value, yu_diag::Diag>> {
    let name = vm.sysvars().get(var.id)?.name.as_str();
    let frames = state
        .gosub_frames
        .get(vm.current_task())
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    match name {
        "_PINT" | "_PFLT" | "_PSTR" => Some(read_pint(frames, st, name, indices)),
        "_RINT" | "_RFLT" | "_RSTR" => Some(read_rint(frames, st, name, indices)),
        "_PFLG" => {
            Some(param_index(indices).map(|n| Value::Int(frames.last().map(|f| f.arg_flags[n] as i64).unwrap_or(0))))
        }
        "_RFLG" => {
            Some(param_index(indices).map(|n| Value::Int(frames.last().map(|f| f.ret_flags[n] as i64).unwrap_or(0))))
        }
        "_DROPFILE_NUM" => Some(Ok(Value::Int(i64::from(state.drop_file_num)))),
        "_DROPFILE" => {
            let n = indices.first().copied().unwrap_or(0);
            if n < 0 {
                return Some(Ok(Value::Str(Vec::new())));
            }
            Some(Ok(Value::Str(
                state.drop_files.get(n as usize).cloned().unwrap_or_default(),
            )))
        }
        "_STR" => Some(read_str(vm, state, st, indices)),
        "_INT" => Some(read_int(vm, state, indices)),
        _ => None,
    }
}
pub(crate) fn note_read(state: &State, d: yu_diag::Diag) {
    let d = if matches!(d.severity, yu_diag::Severity::Fatal) {
        diag::recoverable(
            code::rt::SYSVAR_UNIMPLEMENTED,
            Boundary::Script,
            format!(
                "the read side continued with 0/empty string (was {}): {}",
                d.code, d.detail
            ),
        )
    } else {
        d
    };
    state.read_diags.borrow_mut().push(d);
}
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
pub(crate) use int::read_int;
pub(crate) use int::read_pint;
pub(crate) use int::read_rint;
