use yu_model::event::ArgValue;
use yu_model::event::Domain;
use yu_model::input::MouseSettingsPatch;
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
        self.inputs.input.apply_input(flag("KEY"), flag("PAD"), flag("MOUSE"));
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
        self.inputs.input.apply_mouse(MouseSettingsPatch {
            mode: int("MODE"),
            time_ms: int("TIME"),
            move_reactive: int("MOVE"),
            click_reactive: int("CLICK"),
            wheel_reactive: int("WHEEL"),
            cursor: int("CURSOR"),
            x: int("X"),
            y: int("Y"),
            hx: int("HX"),
            hy: int("HY"),
            id,
        });
        self.emit_domain_from_values("MOUSE", Domain::System, vals);
        Ok(StepOutcome::Continue)
    }
}

pub(crate) type NamedCommandArgs<'a> = smallvec::SmallVec<[(u8, &'a str, yu_model::value::Value); 8]>;

impl Vm {
    pub(crate) fn named_command_values<'a>(
        &mut self,
        st: &ExecState,
        cmd: &'a Cmd,
    ) -> Result<NamedCommandArgs<'a>, VmError> {
        let names: &[String] = &cmd.param_names;
        let mut out = smallvec::SmallVec::new();
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let name = names.get(usize::from(w.rec.kind)).map_or("", String::as_str);

            let value = self.eval_window(st, w)?;
            out.push((w.rec.kind, name, value));
        }
        Ok(out)
    }

    pub(crate) fn emit_domain_from_values(
        &mut self,
        name: &str,
        domain: Domain,
        vals: smallvec::SmallVec<[(u8, &str, Value); 8]>,
    ) {
        let args = vals
            .into_iter()
            .map(|(slot, _, value)| ArgValue::new(slot, value))
            .collect();
        self.emit_domain(domain, name.to_string(), args);
    }
}
