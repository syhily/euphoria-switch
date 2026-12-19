use yu_diag::Boundary;

use crate::ElemType;
use crate::code;
use crate::diag;
use crate::event::ArgValue;
use crate::event::Domain;
use crate::task::StepOutcome;
use crate::value::Value;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;
impl Vm {
    pub(crate) fn op_error(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let params = std::rc::Rc::clone(&cmd.param_names);
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let pname = params.get(usize::from(w.rec.kind)).map(String::as_str).unwrap_or("");
            let v = self.eval_window(st, w)?;
            let Some(rest) = pname.strip_prefix("COM_") else {
                continue;
            };
            let Some(opcode) = self.tables().boot.yscm.index_of(rest) else {
                continue;
            };
            let value = v.as_int().unwrap_or(0) as u8;
            if let Some(slot) = self.command_enable.get_mut(opcode) {
                *slot = value;
            }
        }
        Ok(StepOutcome::Continue)
    }

    #[allow(dead_code)]

    pub(crate) fn op_dialog(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let params: &[String] = &cmd.param_names;
        let mut caption = Vec::new();
        let mut text = Vec::new();
        let mut default_input = Vec::new();
        let mut let_target: Option<crate::expr::LValue> = None;
        let mut letstr_target: Option<crate::expr::LValue> = None;
        let mut okcancel = false;
        let mut yesno = false;
        let mut yesnocancel = false;
        let mut input = false;
        let mut input_limit = 0u32;
        let mut default_button = 0u8;
        let mut icon = crate::dialog::DialogIcon::None;

        let mut ignored_params: Vec<String> = Vec::new();
        let mut event_args: Vec<ArgValue> = Vec::new();
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let pname = params.get(usize::from(w.rec.kind)).map(String::as_str).unwrap_or("");
            match pname {
                "CAPTION" | "STR" | "DEFSTR" => {
                    let v = self.eval_window(st, w)?;
                    let Value::Str(bytes) = v else {
                        return Err(diag::unimplemented(
                            code::rt::VAR_TYPE,
                            Boundary::Script,
                            format!(
                                "the DIALOG[{pname}] expression is not a string (type coercion not evidenced; DIV-RT-044)"
                            ),
                        )
                        .into());
                    };
                    event_args.push(ArgValue::new(w.rec.kind, Value::Str(bytes.clone())));
                    match pname {
                        "CAPTION" => caption = bytes,
                        "STR" => text = bytes,
                        _ => default_input = bytes,
                    }
                }
                "LET" | "LETSTR" => {
                    let lv = self.eval_lvalue_window(st, w)?;
                    if lv.var.id < self.sys_count {
                        return Err(diag::unimplemented(
                            code::rt::SYSVAR_WRITE,
                            Boundary::Script,
                            format!(
                                "DIALOG[{pname}] target is the system variable {} (write semantics not evidenced; DIV-RT-007)",
                                lv.var.display()
                            ),
                        )
                        .into());
                    }
                    if pname == "LET" {
                        let_target = Some(lv);
                    } else {
                        letstr_target = Some(lv);
                    }
                }

                "OK" => {}
                "OKCANCEL" => {
                    okcancel = true;
                    if let Ok(v) = self.eval_window(st, w) {
                        event_args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                "YESNO" => {
                    yesno = true;
                    if let Ok(v) = self.eval_window(st, w) {
                        event_args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                "YESNOCANCEL" => {
                    yesnocancel = true;
                    if let Ok(v) = self.eval_window(st, w) {
                        event_args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                "INPUT" => {
                    input = true;
                    if let Ok(v) = self.eval_window(st, w) {
                        event_args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                "INPUTLIMIT" => {
                    let v = self.eval_window(st, w)?;
                    let n = v.as_int().unwrap_or(0);
                    input_limit = n.max(0).min(i64::from(u32::MAX)) as u32;
                    event_args.push(ArgValue::new(w.rec.kind, v));
                }
                "DEFBUTTON" => {
                    let v = self.eval_window(st, w)?;

                    default_button = match v.as_int().unwrap_or(0) {
                        1..=3 => v.as_int().unwrap_or(0) as u8,
                        _ => 0,
                    };
                    event_args.push(ArgValue::new(w.rec.kind, v));
                }
                "ICON" => {
                    let v = self.eval_window(st, w)?;
                    icon = crate::dialog::DialogIcon::from_slot(v.as_int().unwrap_or(0));
                    event_args.push(ArgValue::new(w.rec.kind, v));
                }
                other => {
                    ignored_params.push(if other.is_empty() {
                        format!("@{}", w.rec.kind)
                    } else {
                        other.to_string()
                    });
                }
            }
        }

        self.emit_domain(Domain::System, "DIALOG", event_args);

        for target in [&let_target, &letstr_target].into_iter().flatten() {
            let var = self.canonical_var(target.var);
            if self.store.shape(var).is_none() {
                return Err(diag::unimplemented(
                    code::rt::VAR_UNDECLARED,
                    Boundary::Script,
                    format!("DIALOG write-back target not declared: {}", var.display()),
                )
                .into());
            }
        }
        if let Some(target) = &let_target {
            let var = self.canonical_var(target.var);
            if let Some(ElemType::Str) = self.store.shape(var).map(|s| s.0) {
                return Err(diag::fatal(
                    code::rt::VAR_TYPE,
                    Boundary::Script,
                    "DIALOG[LET] target must be a numeric variable (engine error 0x18b14)",
                )
                .into());
            }
        }
        if let Some(target) = &letstr_target {
            let var = self.canonical_var(target.var);
            match self.store.shape(var).map(|s| s.0) {
                Some(ElemType::Str) | None => {}
                Some(_) => {
                    return Err(diag::fatal(
                        code::rt::VAR_TYPE,
                        Boundary::Script,
                        "DIALOG[LETSTR] target must be a string variable (engine error 0x18b14)",
                    )
                    .into());
                }
            }
        }

        let buttons = if input {
            crate::dialog::DialogButtons::Ok
        } else if yesnocancel {
            crate::dialog::DialogButtons::YesNoCancel
        } else if yesno {
            crate::dialog::DialogButtons::YesNo
        } else if okcancel {
            crate::dialog::DialogButtons::OkCancel
        } else {
            crate::dialog::DialogButtons::Ok
        };

        let id = self.next_dialog_id;
        self.next_dialog_id = self.next_dialog_id.wrapping_add(1).max(1);
        let task = self.cur_task.clone();
        let codec = self.script_text_codec(st.script_id);
        self.dialogs.push(crate::dialog::DialogRequest {
            id,
            task,
            caption,
            text,
            buttons,
            default_button,
            icon,
            input,
            input_limit,
            default_input,
            let_target,
            letstr_target,
            ignored_params,
            codec,
        });
        Ok(StepOutcome::Yield)
    }
}
