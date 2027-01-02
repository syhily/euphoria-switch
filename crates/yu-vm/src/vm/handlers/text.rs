mod info;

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
    pub(crate) fn apply_text_font(&mut self, cmd: &Cmd, args: &[ArgValue]) {
        let names = &cmd.param_names;
        for a in args {
            let Some(name) = names.get(usize::from(a.slot)).map(String::as_str) else {
                continue;
            };
            let mut v = a.value.as_int().unwrap_or(0);

            if a.offset
                && let Some(current) = self.script_text.text.font_param(name)
            {
                v = current.wrapping_add(v);
            }
            self.script_text.text.apply_font_param(name, v);
        }
    }

    pub(crate) fn op_text(&mut self, st: &ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        use yu_model::text::flag as tflag;

        let names: &[String] = &cmd.param_names;
        let mut vals: smallvec::SmallVec<[(u8, Value); 8]> = smallvec::SmallVec::new();
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let v = self.eval_window(st, w)?;
            vals.push((w.rec.kind, v));
        }
        let get = |n: &str| -> Option<&Value> {
            let slot = names.iter().position(|name| name == n)? as u8;
            vals.iter().rev().find(|(s, _)| *s == slot).map(|(_, v)| v)
        };

        if let Some(Value::Str(b)) = get("ID") {
            let id = b.clone();
            match self.script_text.text_layer_probe.as_mut() {
                Some(probe) => match probe(&id) {
                    Some((w, h)) => {
                        if self.script_text.text.layer_id != id {
                            self.script_text.text.reset_surface_epoch();
                            self.script_text.text.layer_id = id;
                        }
                        self.script_text.text.set_window(Some((w, h)));
                    }
                    None => {
                        self.report(diag::recoverable(
                            code::rt::TEXT_LAYER,
                            Boundary::Script,
                            format!(
                                "TEXT[ID] did not hit an existing layer {:?};\
                                 official TEXT reports an error and returns -1 (keeps old layer,\
                                 skips remaining parameters)",
                                String::from_utf8_lossy(&id)
                            ),
                        ));
                        return Ok(StepOutcome::Yield);
                    }
                },
                None => self.script_text.text.layer_id = id,
            }
        }

        if let Some(v) = get("OUTPUTMODE") {
            self.script_text.text.set_output_mode(v.as_int().unwrap_or(0));
        }

        const CLICK_BUTTONS: [&str; 4] = ["CLICKBUTTON", "CLICKBUTTON2", "CLICKBUTTON3", "CLICKBUTTON4"];
        const SKIP_BUTTONS: [&str; 4] = ["SKIPBUTTON", "SKIPBUTTON2", "SKIPBUTTON3", "SKIPBUTTON4"];
        for (i, name) in CLICK_BUTTONS.iter().enumerate() {
            if let Some(v) = get(name) {
                yu_model::text::TextState::set_button(
                    &mut self.script_text.text.click_buttons[i],
                    v.as_int().unwrap_or(0),
                );
            }
        }
        for (i, name) in SKIP_BUTTONS.iter().enumerate() {
            if let Some(v) = get(name) {
                yu_model::text::TextState::set_button(
                    &mut self.script_text.text.skip_buttons[i],
                    v.as_int().unwrap_or(0),
                );
            }
        }

        if let Some(v) = get("WAIT") {
            self.script_text.text.wait_ms = v.as_int().unwrap_or(0);
        }

        if get("CLICK").and_then(|v| v.as_int()) == Some(1) {
            self.script_text.text.push_flag_sized(tflag::CLICK);
            if self.script_text.text.output_mode != 0 {
                return Ok(StepOutcome::Yield);
            }
        }

        for (name, flag) in [
            ("RETURN", tflag::RETURN),
            ("PAGE", tflag::PAGE),
            ("CLICKRETURN", tflag::CLICK_RETURN),
            ("CLICKPAGE", tflag::CLICK_PAGE),
        ] {
            if get(name).and_then(|v| v.as_int()) == Some(1) {
                self.script_text.text.push_flag_sized(flag);
            }
        }

        if get("CLEAR").and_then(|v| v.as_int()) == Some(1) {
            self.script_text.text.clear();
        }

        for name in ["AUTORETURN", "AUTOPAGE", "AUTOCLICK"] {
            if let Some(v) = get(name) {
                let n = v.as_int().unwrap_or(0);
                match name {
                    "AUTORETURN" => self.script_text.text.autoreturn = n,
                    "AUTOPAGE" => self.script_text.text.autopage = n,
                    _ => self.script_text.text.autoclick = n,
                }
            }
        }
        Ok(StepOutcome::Continue)
    }
}
