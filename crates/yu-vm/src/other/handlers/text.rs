use crate::event::VmEvent;
use crate::expr::LValue;
use crate::task::StepOutcome;
use crate::value::{ElemType, Value};
use crate::vm::{Cmd, ExecState, Vm, VmError};
use crate::{code, diag};
use yu_diag::Boundary;

impl Vm {
    pub(crate) fn other_op_text_file(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let names: &[String] = &cmd.param_names;
        let mut file: Option<Vec<u8>> = None;
        let mut target: Option<LValue> = None;
        let mut clear = false;
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let name = names
                .get(usize::from(w.rec.kind))
                .map(String::as_str)
                .unwrap_or("");
            match name {
                "FILE" => match self.eval_window(st, w)? {
                    Value::Str(bytes) => file = Some(bytes),
                    other => {
                        self.report(diag::recoverable(
                            code::rt::VAR_TYPE,
                            Boundary::Script,
                            format!("TEXT[FILE] needs a string; got {}", other.type_name()),
                        ));
                        return Ok(StepOutcome::Continue);
                    }
                },
                "LET" => target = Some(self.eval_lvalue_window(st, w)?),
                "CLEAR" => {
                    if let Ok(v) = self.eval_window(st, w) {
                        clear = v.as_int() == Some(1);
                    }
                }
                _ => {
                    let _ = self.eval_window(st, w);
                }
            }
        }
        let Some(bytes) = file else {
            if clear {
                self.clear_text();
            }
            self.emit(VmEvent::SystemCall {
                frame: self.frame(),
                name: "TEXT".to_string(),
                args: Vec::new(),
            });
            return Ok(StepOutcome::Continue);
        };

        let Some(lv) = target else {
            if clear {
                self.clear_text();
            }
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "TEXT[FILE] missing the LET target (555 semantics: FILE requires LET)",
            ));
            return Ok(StepOutcome::Continue);
        };

        let mut path = bytes;
        normalize_text_file_path(&mut path, self.script_text_codec(st.script_id));
        let Some(data) = self.open_asset(&path) else {
            self.report(diag::recoverable(
                code::rt::TEXT_FILE,
                Boundary::Script,
                format!(
                    "TEXT[FILE] cannot open {:?} (the official handler returns -1 and the caller falls back)",
                    String::from_utf8_lossy(&path)
                ),
            ));
            return Ok(StepOutcome::Yield);
        };

        if clear {
            self.clear_text();
        }
        let var = self.canonical_var(lv.var);
        let Some((ty, dims)) = self.var_shape(var) else {
            self.report(diag::recoverable(
                code::rt::VAR_UNDECLARED,
                Boundary::Script,
                format!("TEXT[LET] target not declared: {}", var.display()),
            ));
            return Ok(StepOutcome::Continue);
        };
        if ty != ElemType::Str || dims.len() != 1 {
            self.report(diag::recoverable(
                code::rt::VAR_SHAPE,
                Boundary::Script,
                format!(
                    "TEXT[LET] must be a one-dimensional string array; target {} = {}{:?} (official error 0x18b14)",
                    var.display(),
                    ty.as_str(),
                    dims
                ),
            ));
            return Ok(StepOutcome::Continue);
        }
        if !lv.indices.is_empty() {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "TEXT[LET] target carries indices (555 semantics requires the whole string array)",
            ));
            return Ok(StepOutcome::Continue);
        }
        let limit = dims[0];
        let lines = text_file_lines(&data);
        if let Some(state) = self.other.as_mut() {
            state.last_text_lines = lines.len();
        }
        self.report(diag::verbose(
            code::rt::TEXT_FILE_LINES,
            Boundary::Script,
            format!(
                "TEXT[FILE] {:?}: {} lines -> {} (cap {limit})",
                String::from_utf8_lossy(&path),
                lines.len(),
                var.display()
            ),
        ));
        let lines = self.rewrite_scenario_lines(st, &path, lines);
        for (index, line) in lines.into_iter().enumerate() {
            if index >= limit {
                break;
            }
            if let Err(d) = self
                .store_mut()
                .write(var, &[index as i64], &Value::Str(line))
            {
                self.report(d);
                break;
            }
        }
        self.emit(VmEvent::SystemCall {
            frame: self.frame(),
            name: "TEXT".to_string(),
            args: Vec::new(),
        });
        Ok(StepOutcome::Continue)
    }

    fn rewrite_scenario_lines(
        &mut self,
        st: &ExecState,
        path: &[u8],
        lines: Vec<Vec<u8>>,
    ) -> Vec<Vec<u8>> {
        if self.translation.is_none() {
            return lines;
        }
        let codec = self.script_text_codec(st.script_id);
        let (chars, _) = codec.decode_lossy(path);
        let file: String = chars.into_iter().collect();
        let mut state = yu_format::scenario::LineState::default();
        let mut out = Vec::with_capacity(lines.len());
        for (index, line) in lines.into_iter().enumerate() {
            let line_no = u32::try_from(index + 1).unwrap_or(u32::MAX);
            let units = self
                .translation
                .as_mut()
                .and_then(|table| table.lookup_scenario(&file, line_no));
            let Some(units) = units else {
                let _ = yu_format::scenario::scan_units(codec, &line, &mut state);
                out.push(line);
                continue;
            };
            let replacements: Vec<yu_format::scenario::Replacement<'_>> = units
                .iter()
                .map(|unit| yu_format::scenario::Replacement {
                    seq: unit.seq,
                    kind: unit.kind,
                    name: &unit.name,
                    bytes: &unit.bytes,
                })
                .collect();
            match yu_format::scenario::rewrite_line(codec, &line, &mut state, &replacements) {
                Ok(rewritten) => out.push(rewritten),
                Err(error) => {
                    if let Some(table) = self.translation.as_mut() {
                        table.note_rewrite_error();
                    }
                    self.report(diag::recoverable(
                        code::rt::TEXT_FILE,
                        Boundary::Script,
                        format!(
                            "translated line rewrite failed {file} line {line_no}: {error} (keeping the original line)"
                        ),
                    ));
                    out.push(line);
                }
            }
        }
        out
    }
}

pub fn normalize_text_file_path(path: &mut [u8], codec: yu_format::Codec) {
    let mut i = 0usize;
    while i < path.len() {
        let b = path[i];
        if codec.is_lead(b) {
            i += if codec == yu_format::Codec::Utf8 {
                codec.unit_len_at(path, i).max(1)
            } else {
                2
            };
            continue;
        }
        if b.is_ascii_uppercase() {
            path[i] = b + 0x20;
        } else if b == b'/' {
            path[i] = b'\\';
        }
        i += 1;
    }
}

pub fn text_file_lines(data: &[u8]) -> Vec<Vec<u8>> {
    let mut buf = Vec::with_capacity(data.len() + 2);
    buf.extend_from_slice(data);
    buf.extend_from_slice(b"\r\n");
    let mut lines = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < buf.len() {
        match buf[i] {
            b'\r' => {
                let mut line = buf[start..i].to_vec();
                line.push(0x0d);
                lines.push(line);
                i += 1;
                if i < buf.len() && buf[i] == b'\n' {
                    i += 1;
                }
                start = i;
            }
            b'\n' => {
                let mut line = buf[start..i].to_vec();
                line.push(0x0d);
                lines.push(line);
                i += 1;
                start = i;
            }
            _ => i += 1,
        }
    }

    lines.push(Vec::new());
    lines.push(Vec::new());
    lines
}
