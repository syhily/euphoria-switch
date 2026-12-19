mod layer;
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
    pub(crate) fn op_load(&mut self, st: &ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let names: &[String] = &cmd.param_names;
        let mut file: Option<String> = None;
        let mut dno: Option<i64> = None;
        let mut target: Option<LValue> = None;
        let mut layer_id = false;
        let mut layer_id_bytes: Option<Vec<u8>> = None;
        let mut args: Vec<ArgValue> = Vec::new();
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let name = names.get(usize::from(w.rec.kind)).map(String::as_str).unwrap_or("");
            match name {
                "LET" => {
                    let lv = self.eval_lvalue_window(st, w)?;
                    let var = self.canonical_var(lv.var);
                    if let Ok(v) = self.read_var(st, var, &lv.indices) {
                        args.push(ArgValue::with_ref(w.rec.kind, v, var));
                    }
                    target = Some(lv);
                }
                "FILE" => {
                    if let Ok(v) = self.eval_window(st, w) {
                        if let Value::Str(bytes) = &v {
                            file = Some(
                                yu_format::Codec::Cp932
                                    .decode(bytes, b"load-file")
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
        self.emit_domain(Domain::Save, "LOAD", args);
        if layer_id {
            return self.op_load_layer(file.as_deref(), dno, layer_id_bytes.as_deref());
        }

        let Some(file) = file else {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "LOAD missing FILE",
            ));
            return Ok(StepOutcome::Continue);
        };
        let Some(dno) = dno else {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "LOAD missing DNO",
            ));
            return Ok(StepOutcome::Continue);
        };
        if !(1..=1024).contains(&dno) {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                format!("LOAD DNO={dno} out of range (1..=1024)"),
            ));
            return Ok(StepOutcome::Continue);
        }

        let snap = match self.save_host.as_mut() {
            Some(host) => match host.load_var(&Self::ensure_sd_ext(&file), dno as u32) {
                Ok(snap) => snap,
                Err(d) => {
                    self.report(d);
                    return Ok(StepOutcome::Continue);
                }
            },
            None => return Ok(StepOutcome::Continue),
        };
        let Some(lv) = target else {
            return Ok(StepOutcome::Continue);
        };
        let var = self.canonical_var(lv.var);
        if let Err(d) = self.restore_snapshot(var, &lv.indices, &snap) {
            self.report(d);
        }
        Ok(StepOutcome::Continue)
    }
}
