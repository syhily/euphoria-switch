use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::event::ArgValue;
use yu_model::value::Value;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;

impl Vm {
    pub(crate) fn op_info(&mut self, st: &ExecState, cmd: &Cmd, name: &str) -> Result<StepOutcome, VmError> {
        let params: &[String] = &cmd.param_names;

        let mut targets: smallvec::SmallVec<[yu_model::expr::LValue; 1]> = smallvec::SmallVec::new();

        let mut query_args: smallvec::SmallVec<[ArgValue; 8]> = smallvec::SmallVec::new();
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let pname = params.get(usize::from(w.rec.kind)).map_or("", String::as_str);
            if pname == "LET" {
                let lv = self.eval_lvalue_window(st, w)?;
                targets.push(lv);
                continue;
            }
            if let Ok(v) = self.eval_window(st, w) {
                query_args.push(ArgValue::new(w.rec.kind, v));
            }
        }

        if targets.is_empty() {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                format!("{name} missing the LET target"),
            ));
            return Ok(StepOutcome::Continue);
        }
        let Some(mut host) = self.hosts.graphics_host.take() else {
            self.report_unimplemented(
                name,
                "no GraphicsHost installed: INFO queries cannot read graphics state during script execution",
            );
            return Ok(StepOutcome::Continue);
        };

        let result = host.query(name, &query_args);
        let mut value = match result {
            Ok(v) => Some(v),
            Err(d) => {
                let wanted = query_args.iter().find_map(|a| {
                    params
                        .get(usize::from(a.slot))
                        .map(String::as_str)
                        .filter(|n| matches!(*n, "SX" | "SY" | "COLOR" | "ONMOUSE" | "ONMOUSE2" | "ONMOUSE3"))
                });
                let mut resolved = None;
                if name == "CGINFO" && wanted.is_some() {
                    let slot_of = |want: &str| params.iter().position(|p| p == want).map(|i| i as u8);
                    if let (Some(mfile_slot), Some(id_slot)) = (slot_of("MFILE"), slot_of("ID")) {
                        let idno_slot = slot_of("IDNO").or_else(|| slot_of("NO"));
                        let mut ask: Vec<ArgValue> = query_args
                            .iter()
                            .filter(|a| a.slot == id_slot || Some(a.slot) == idno_slot)
                            .cloned()
                            .collect();
                        ask.push(ArgValue::new(mfile_slot, Value::Int(1)));
                        if let Ok(Value::Str(key)) = host.query("CGINFO", &ask)
                            && !key.is_empty()
                        {
                            let (w, h) = self.resolve_asset_size(&key).unwrap_or((0, 0));

                            host.note_asset_size(&key, w, h);
                            resolved = match wanted {
                                Some("SX") => Some(Value::Int(i64::from(w))),
                                Some("SY") => Some(Value::Int(i64::from(h))),

                                _ => host.query(name, &query_args).ok(),
                            };
                        }
                    }
                }
                match resolved {
                    Some(v) => Some(v),
                    None => {
                        self.hosts.graphics_host = Some(host);
                        self.report(d);
                        return Ok(StepOutcome::Continue);
                    }
                }
            }
        };
        self.hosts.graphics_host = Some(host);
        if let Some(v) = value.take() {
            let last_idx = targets.len().saturating_sub(1);
            for (i, t) in targets.iter().enumerate() {
                if (name == "WINDOWINFO" || name == "MENUINFO") && matches!(v, Value::Str(_)) {
                    let var = self.canonical_var(t.var);
                    if !matches!(self.store.shape(var), Some((yu_model::value::ElemType::Str, _))) {
                        continue;
                    }
                }
                if i == last_idx {
                    self.write_target_owned(st, t, v)?;
                    break;
                } else {
                    self.write_target(st, t, &v)?;
                }
            }
        }
        Ok(StepOutcome::Continue)
    }
}
