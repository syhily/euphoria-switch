use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;

use crate::vm::Cmd;
use crate::vm::VmError;

pub(crate) fn windows_error(cmd: &Cmd, detail: &str) -> yu_diag::Diag {
    diag::fatal(
        code::rt::CMD_WINDOWS,
        Boundary::Script,
        format!("{}: {detail} (actually got {} windows)", cmd.name, cmd.windows.len()),
    )
}

pub(crate) fn checked_param_index(
    n: usize,
    opcode: u8,
    slot: u8,
    vm: &crate::vm::Vm,
    command: &str,
) -> Result<usize, VmError> {
    if (1..=16).contains(&n) {
        return Ok(n - 1);
    }
    let pname = vm.param_name(opcode, slot).unwrap_or_default();

    param_slot_index(&pname, slot, command)
}

pub(crate) fn param_slot_index(name: &str, slot: u8, command: &str) -> Result<usize, VmError> {
    let n = param_index_of(name).unwrap_or(1);
    if !(1..=16).contains(&n) {
        return Err(diag::fatal(
            code::rt::CMD_WINDOWS,
            Boundary::Script,
            format!(
                "{command} argument `{name}` (slot {slot}) number {n} outside 1..16 (project ysc table anomaly; DIV-RT-034)"
            ),
        )
        .into());
    }
    Ok(n - 1)
}

pub(crate) fn param_index_of(name: &str) -> Option<usize> {
    let digits: String = name
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    if digits.is_empty() {
        Some(1)
    } else {
        digits.parse().ok()
    }
}
