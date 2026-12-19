use yu_model::event::Domain;
use yu_model::value::Value;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;

impl Vm {
    pub(crate) fn op_input(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let vals = self.named_command_values(st, cmd)?;
        let get = |name: &str| -> Option<&Value> { vals.iter().rev().find(|(_, n, _)| *n == name).map(|(_, _, v)| v) };
        let flag = |name: &str| get(name).and_then(|v| v.as_int()).map(|v| v != 0);
        self.input.apply_input(flag("KEY"), flag("PAD"), flag("MOUSE"));
        self.emit_domain_from_values("INPUT", Domain::System, vals);
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn op_mouse(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let vals = self.named_command_values(st, cmd)?;
        let get = |name: &str| -> Option<&Value> { vals.iter().rev().find(|(_, n, _)| *n == name).map(|(_, _, v)| v) };
        let int = |name: &str| get(name).and_then(|v| v.as_int());
        let id = match get("ID") {
            Some(Value::Str(bytes)) => Some(bytes.as_slice()),
            _ => None,
        };
        self.input.apply_mouse(
            int("MODE"),
            int("TIME"),
            int("MOVE"),
            int("CLICK"),
            int("WHEEL"),
            int("CURSOR"),
            int("X"),
            int("Y"),
            int("HX"),
            int("HY"),
            id,
        );
        self.emit_domain_from_values("MOUSE", Domain::System, vals);
        Ok(StepOutcome::Continue)
    }
}
