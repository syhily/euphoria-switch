use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::event::ArgValue;
use yu_model::event::Domain;
use yu_model::expr::LValue;
use yu_model::value::Value;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;

impl Vm {
    pub(crate) fn op_save(&mut self, st: &ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let names: &[String] = &cmd.param_names;
        let mut file: Option<String> = None;
        let mut dno: Option<i64> = None;
        let mut set: Option<(LValue, Value)> = None;
        let mut layer_id = false;
        let mut layer_id_bytes: Option<Vec<u8>> = None;
        let mut args: Vec<ArgValue> = Vec::new();
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let name = names.get(usize::from(w.rec.kind)).map(String::as_str).unwrap_or("");
            match name {
                "SET" => {
                    let lv = self.eval_lvalue_window(st, w)?;
                    let var = self.canonical_var(lv.var);
                    let v = self.read_var(st, var, &lv.indices)?;
                    args.push(ArgValue::with_ref(w.rec.kind, v.clone(), var));
                    set = Some((lv, v));
                }
                "FILE" => {
                    if let Ok(v) = self.eval_window(st, w) {
                        if let Value::Str(bytes) = &v {
                            file = Some(
                                yu_format::Codec::Cp932
                                    .decode(bytes, b"save-file")
                                    .unwrap_or_else(|_| String::from_utf8_lossy(bytes).into_owned()),
                            );
                        }
                        args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                "DNO" => {
                    if let Ok(v) = self.eval_window(st, w) {
                        dno = v.as_int();
                        args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                "ID" => {
                    layer_id = true;
                    if let Ok(v) = self.eval_window(st, w) {
                        if let Value::Str(bytes) = &v {
                            layer_id_bytes = Some(bytes.clone());
                        }
                        args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                _ => {
                    if let Ok(v) = self.eval_window(st, w) {
                        args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
            }
        }
        self.emit_domain(Domain::Save, "SAVE", args);

        if let Some(dno) = dno {
            if !(1..=1024).contains(&dno) {
                self.report(diag::recoverable(
                    code::rt::CMD_SLOT,
                    Boundary::Script,
                    format!("SAVE DNO={dno} out of range (1..=1024)"),
                ));
                return Ok(StepOutcome::Continue);
            }
            let dno = dno as u32;

            if layer_id {
                let Some(id) = layer_id_bytes.as_deref() else {
                    return Ok(StepOutcome::Continue);
                };
                let captured = match self.graphics_host.as_mut() {
                    Some(host) => match host.capture_layer(id) {
                        Ok(img) => img,
                        Err(d) => {
                            self.report(d);
                            None
                        }
                    },
                    None => None,
                };
                match captured {
                    Some(image) => {
                        let failure = match self.save_host.as_mut() {
                            Some(host) => host.reserve_image(dno, &image).err(),
                            None => None,
                        };
                        if let Some(d) = failure {
                            return Err(VmError::from(self.locate(d)));
                        }
                    }
                    None => self.report_unimplemented(
                        "SAVE",
                        "SAVE[ID] layer snapshot: the graphics host provided no layer pixels",
                    ),
                }
            } else if let Some((lv, v)) = set {
                let var = self.canonical_var(lv.var);
                let snap = self.var_snapshot_at(var, &lv.indices, &v);
                match snap {
                    Some(snap) => {
                        let failure = match self.save_host.as_mut() {
                            Some(host) => host.reserve(dno, var, &snap).err(),
                            None => None,
                        };
                        if let Some(d) = failure {
                            return Err(VmError::from(self.locate(d)));
                        }
                    }
                    None => {
                        self.report(diag::recoverable(
                            code::rt::VAR_UNDECLARED,
                            Boundary::Script,
                            format!("SAVE[SET] target not declared: {}", var.display()),
                        ));
                    }
                }
            }
        }

        if let Some(file) = file {
            let raw_name = file.replace('/', "\\");
            if raw_name.contains('\\') {
                self.report(diag::recoverable(
                    code::rt::CMD_SLOT,
                    Boundary::Script,
                    format!("SAVE[FILE] must not contain a path separator: {file}"),
                ));
                return Ok(StepOutcome::Continue);
            }
            if yu_format::Codec::Cp932.encode_lossy(&raw_name).len() > 32 {
                self.report(diag::recoverable(
                    code::rt::CMD_SLOT,
                    Boundary::Script,
                    format!("SAVE[FILE] name exceeds 32 bytes: {file}"),
                ));
                return Ok(StepOutcome::Continue);
            }
            let name = Self::ensure_sd_ext(&raw_name);
            let failure = match self.save_host.as_mut() {
                Some(host) => host.flush(&name).err(),
                None => None,
            };
            if let Some(d) = failure {
                return Err(VmError::from(self.locate(d)));
            }
        }
        Ok(StepOutcome::Continue)
    }
}
