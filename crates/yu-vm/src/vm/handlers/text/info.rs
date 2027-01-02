use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::event::VmEvent;
use yu_model::value::Value;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;
use crate::vm::handlers::char_ops::into_str_bytes;

fn apply_speaker_name_prefix(prefixes: &[(Vec<u8>, Vec<u8>)], raw: Vec<u8>) -> Vec<u8> {
    for (match_prefix, display_prefix) in prefixes {
        if let Some(rest) = raw.strip_prefix(match_prefix.as_slice()) {
            let mut out = Vec::with_capacity(display_prefix.len() + rest.len());
            out.extend_from_slice(display_prefix);
            out.extend_from_slice(rest);
            return out;
        }
    }
    raw
}

impl Vm {
    pub(crate) fn op_textinfo(&mut self, st: &ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let names: &[String] = &cmd.param_names;
        let mut target: Option<yu_model::expr::LValue> = None;

        let mut present: smallvec::SmallVec<[u8; 8]> = smallvec::SmallVec::new();
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            match names.get(usize::from(w.rec.kind)).map(String::as_str) {
                Some("LET") => target = Some(self.eval_lvalue_window(st, w)?),
                Some("") | None => {}

                Some(_) => present.push(w.rec.kind),
            }
        }
        let Some(target) = target else {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "TEXTINFO missing the LET target",
            ));
            return Ok(StepOutcome::Continue);
        };
        for name in ["OUTPUTMODE", "CX", "CY", "CLICK", "AUTORETURN", "AUTOPAGE", "AUTOCLICK"] {
            let slot = names
                .iter()
                .position(|n| n == name)
                .and_then(|index| u8::try_from(index).ok());
            if !slot.is_some_and(|slot| present.contains(&slot)) {
                continue;
            }
            let v = match name {
                "OUTPUTMODE" => i64::from(self.script_text.text.output_mode),
                "CX" => self.script_text.text.cursor_x,
                "CY" => self.script_text.text.cursor_y,
                "CLICK" => i64::from(self.script_text.text.click),
                "AUTORETURN" => self.script_text.text.autoreturn,
                "AUTOPAGE" => self.script_text.text.autopage,
                _ => self.script_text.text.autoclick,
            };
            self.write_target(st, &target, &Value::Int(v))?;
            return Ok(StepOutcome::Continue);
        }
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn op_text_out(&mut self, st: &ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }

            let bytes = into_str_bytes(self.eval_window(st, w)?)?;

            if self.script_text.text.bytes.len() + bytes.len() >= 0x1ffe {
                self.report(diag::recoverable(
                    code::rt::TEXT_OUT_LIMIT,
                    Boundary::Script,
                    format!(
                        "after `_` write, _TEXT reached {} bytes >= 0x1FFE (official 0x18e70, returns -1 and yields)",
                        self.script_text.text.bytes.len() + bytes.len()
                    ),
                ));
                return Ok(StepOutcome::Yield);
            }
            if bytes.len() > 0x400 {
                self.report(diag::recoverable(
                    code::rt::TEXT_OUT_LIMIT,
                    Boundary::Script,
                    format!(
                        "`_` source string is {} bytes > 0x400 (official 0x18e8e, returns -1 and yields)",
                        bytes.len()
                    ),
                ));
                return Ok(StepOutcome::Yield);
            }
            let folded = yu_model::text::TextState::fold_text_out_bytes(&bytes);
            self.append_text_for_script(&folded);
            self.hosts.emit(VmEvent::Text {
                frame: self.clock.frame(),
                id: self.script_text.text.layer_id.clone(),
                bytes: folded,
            });
        }
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn op_word(&mut self, st: &ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let Some(w) = cmd.windows.first() else {
            return Err(diag::fatal(code::rt::CMD_WINDOWS, Boundary::Script, "WORD missing text window").into());
        };

        let translated = self.script_text.translation.as_ref().and_then(|table| {
            let raw = table.lookup_word(st.script_id, cmd.pc)?;
            if self.script_text.text.bytes.is_empty() {
                Some(apply_speaker_name_prefix(table.speaker_name_prefixes(), raw))
            } else {
                Some(raw)
            }
        });
        let payload = translated.unwrap_or_else(|| w.payload.clone());
        if self.script_text.text.bytes.len() + payload.len() > 0x1ffe {
            self.report(diag::recoverable(
                code::rt::TEXT_OUT_LIMIT,
                Boundary::Script,
                format!(
                    "after WORD write, _TEXT reached {} bytes > 0x1FFE (official 0x18e70, returns -1 and yields)",
                    self.script_text.text.bytes.len() + payload.len()
                ),
            ));
            return Ok(StepOutcome::Yield);
        }
        self.append_text_for_script(&payload);
        self.hosts.emit(VmEvent::Text {
            frame: self.clock.frame(),
            id: self.script_text.text.layer_id.clone(),
            bytes: payload,
        });
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn op_returncode(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        use yu_model::text::flag as tflag;

        let (_line_id, packed_line, next_voice) = match cmd.windows.first() {
            Some(w) => {
                let id = u32::from(w.rec.kind) | (u32::from(w.rec.flag) << 8);
                (id, id | (u32::from(w.rec.slot) << 16), w.rec.length)
            }
            None => (0, 0, 0),
        };
        st.text_line = i64::from(packed_line as i32);
        st.next_voice = i64::from(next_voice as i32);

        if self.script_text.text.output_mode != 0 {
            if self.script_text.text.autoclick != 0 {
                self.script_text.text.push_flag_sized(tflag::CLICK);
            }
            if self.script_text.text.autoreturn != 0 {
                self.script_text.text.push_flag_sized(tflag::RETURN);
            }
            if self.script_text.text.autopage != 0 {
                self.script_text.text.push_flag(tflag::PAGE);
            }
        } else {
            self.script_text.text.clear_pending = true;
        }
        self.script_text.text.push_flag(tflag::END);
        Ok(StepOutcome::TextYield)
    }
}
