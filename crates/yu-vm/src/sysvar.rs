mod kind;
mod pad;
mod read;
mod time;

pub(crate) use kind::SysvarKind;
pub(crate) use kind::build_kind_table;
pub(crate) use kind::kind_of;
pub use pad::pad_code;
pub use pad::parse_pad_name;
pub use read::read;
pub use time::civil_from_days;
pub use time::days_from_civil;
pub use time::time_field;
pub use time::time_field_local;
use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::value::Value;

use crate::vm::Vm;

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

fn undoc(name: &str) -> yu_diag::Diag {
    diag::unimplemented(
        code::rt::SYSVAR_UNIMPLEMENTED,
        Boundary::Script,
        format!(
            "{name}: the project's ycd declares this variable, but the official manual has no page for it (missing source layer 1)\
             => not implemented (DIV-RT-007)"
        ),
    )
}

fn read_button(vm: &Vm, name: &str, indices: &[i64], id: u16) -> Result<Value, yu_diag::Diag> {
    if indices.is_empty()
        && let Some(code) = vm.inputs.binding().key_code_of_id(id)
    {
        return Ok(Value::Int(vm.inputs.input().counter_code(i64::from(code))));
    }

    match name {
        "_MOUSE_X" => return Ok(Value::Int(vm.inputs.input().cursor().0)),
        "_MOUSE_Y" => return Ok(Value::Int(vm.inputs.input().cursor().1)),

        "_MOUSE_X0" => return Ok(Value::Int(vm.inputs.input().cursor().0)),
        "_MOUSE_Y0" => return Ok(Value::Int(vm.inputs.input().cursor().1)),
        "_MOUSE_X1" | "_MOUSE_X2" | "_MOUSE_X3" | "_MOUSE_Y1" | "_MOUSE_Y2" | "_MOUSE_Y3" => return Ok(Value::Int(0)),
        "_KEY_ANY" => return Ok(Value::Int(vm.inputs.input().any_counter())),
        _ => {}
    }
    let button = name.trim_start_matches('_');

    if let Some((rest, is_num)) = parse_pad_name(name) {
        let code = pad_code(rest, indices).ok_or_else(|| {
            diag::fatal(
                code::rt::SYSVAR_UNIMPLEMENTED,
                Boundary::Script,
                format!("{name}: index shape mismatch (gamepad needs [n] or [n,m])"),
            )
        })?;
        return Ok(Value::Int(vm.inputs.input().pad_counter(code, is_num)));
    }
    if !indices.is_empty() {
        return Err(diag::fatal(
            code::rt::SYSVAR_UNIMPLEMENTED,
            Boundary::Script,
            format!("{name} is a scalar but got {} indices", indices.len()),
        ));
    }
    vm.inputs.binding().key_id(button).ok_or_else(|| {
        diag::fatal(
            code::rt::SYSVAR_UNIMPLEMENTED,
            Boundary::Script,
            format!("{name}: the project's ycd does not declare this button (input binding missing)"),
        )
    })?;
    Ok(Value::Int(vm.inputs.input().counter(button)))
}
