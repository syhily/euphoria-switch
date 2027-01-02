use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::event::ArgValue;
use yu_model::event::Domain;
use yu_model::value::Value;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;

impl Vm {
    pub(crate) fn op_clipact(&mut self, st: &ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let params = std::rc::Rc::clone(&cmd.param_names);
        let mut text_present = false;
        let mut set: Option<Vec<u8>> = None;
        let mut args: Vec<ArgValue> = Vec::new();
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let pname = params.get(usize::from(w.rec.kind)).map_or("", String::as_str);
            match pname {
                "TEXT" => {
                    text_present = true;
                    if let Ok(v) = self.eval_window(st, w) {
                        args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                "SET" => {
                    let v = self.eval_window(st, w)?;
                    let Value::Str(bytes) = v else {
                        return Err(diag::unimplemented(
                            code::rt::VAR_TYPE,
                            Boundary::Script,
                            "the CLIPACT[SET] expression is not a string (type coercion not evidenced; DIV-RT-045)"
                                .to_string(),
                        )
                        .into());
                    };
                    args.push(ArgValue::new(w.rec.kind, Value::Str(bytes.clone())));
                    set = Some(bytes);
                }
                other => {
                    return Err(diag::unimplemented(
                        code::rt::CMD_UNIMPLEMENTED,
                        Boundary::Script,
                        format!("CLIPACT argument {other} does not appear in the official handler; DIV-RT-045"),
                    )
                    .into());
                }
            }
        }

        if !text_present || set.is_none() {
            return Ok(StepOutcome::Continue);
        }
        self.dialogs.clipboard = set.unwrap_or_default();
        self.emit_domain(Domain::System, "CLIPACT", args);
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn op_clipinfo(&mut self, st: &ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let params = std::rc::Rc::clone(&cmd.param_names);
        let mut text_present = false;
        let mut target: Option<yu_model::expr::LValue> = None;
        let mut args: Vec<ArgValue> = Vec::new();
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let pname = params.get(usize::from(w.rec.kind)).map_or("", String::as_str);
            match pname {
                "TEXT" => {
                    text_present = true;
                    if let Ok(v) = self.eval_window(st, w) {
                        args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                "LET" => target = Some(self.eval_lvalue_window(st, w)?),
                other => {
                    return Err(diag::unimplemented(
                        code::rt::CMD_UNIMPLEMENTED,
                        Boundary::Script,
                        format!("CLIPINFO argument {other} does not appear in the official handler; DIV-RT-045"),
                    )
                    .into());
                }
            }
        }
        self.emit_domain(Domain::System, "CLIPINFO", args);

        if !text_present {
            return Ok(StepOutcome::Continue);
        }
        let Some(target) = target else {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "CLIPINFO[TEXT] missing the LET target".to_string(),
            ));
            return Ok(StepOutcome::Continue);
        };
        let filtered: Vec<u8> = self.dialogs.clipboard.iter().copied().filter(|b| *b >= 0x20).collect();
        self.write_target(st, &target, &Value::Str(filtered))?;
        Ok(StepOutcome::Continue)
    }
}
