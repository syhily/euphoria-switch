mod commands;
mod events;

use yu_diag::Diag;

use crate::error;
use crate::layer::Layer;
use crate::layer::LayerStatus;

pub(super) fn note_at(existing: &mut error::FrameDiag, script: &str, pc: u32, cmd: &str) {
    if existing
        .at
        .iter()
        .any(|a| a.pc == pc && a.script == script && a.cmd.as_deref() == Some(cmd))
    {
        return;
    }
    existing.push_at(&error::DiagAt {
        script: script.to_string(),
        pc,
        cmd: Some(cmd.to_string()),
    });
}

pub fn arg_type_diag(command: &str, name: &str, expected: &str) -> Diag {
    error::recoverable(error::code::ARG_TYPE, format!("{command}[{name}] expects {expected}"))
}

pub fn mark_param_unimplemented(layer: &mut Layer, reason: &'static str) {
    if matches!(layer.param_status, LayerStatus::Executable) {
        layer.param_status = LayerStatus::Unimplemented(reason);
        layer.refresh_status();
    }
}
