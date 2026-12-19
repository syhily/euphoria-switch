use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::value::Value;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;

impl Vm {
    pub(crate) fn op_csv(&mut self, st: &ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let names: &[String] = &cmd.param_names;
        let mut file: Option<Vec<u8>> = None;
        let mut target: Option<yu_model::expr::LValue> = None;
        let mut line: Option<i64> = None;
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let name = names.get(usize::from(w.rec.kind)).map(String::as_str).unwrap_or("");

            match name {
                "LET" => target = Some(self.eval_lvalue_window(st, w)?),
                "FILE" => {
                    if let Ok(v) = self.eval_window(st, w)
                        && let Value::Str(bytes) = v
                    {
                        file = Some(bytes);
                    }
                }
                "LINE" => {
                    if let Ok(v) = self.eval_window(st, w) {
                        line = v.as_int();
                    }
                }
                _ => {
                    let _ = self.eval_window(st, w);
                }
            }
        }
        let Some(target) = target else {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "CSV missing the LET argument".to_string(),
            ));
            return Ok(StepOutcome::Continue);
        };
        let Some(path) = file else {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "CSV missing the FILE argument".to_string(),
            ));
            return Ok(StepOutcome::Continue);
        };
        let Some(bytes) = self.open_asset(&path) else {
            self.report(diag::recoverable(
                code::rt::CSV,
                Boundary::Script,
                format!(
                    "CSV file `{}` unreadable (official fopen failure ⇒ returns -1 and yields this frame)",
                    String::from_utf8_lossy(&path)
                ),
            ));
            return Ok(StepOutcome::Yield);
        };

        let cells: Vec<Vec<u8>> = parse_csv_cells_lined(&bytes, self.script_codec)
            .into_iter()
            .filter(|(ln, _)| line.is_none_or(|target| target <= 0 || *ln as i64 == target))
            .map(|(_, cell)| cell)
            .collect();
        self.write_csv_cells(st, &target, cells, "CSV")?;
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn write_csv_cells(
        &mut self,
        st: &ExecState,
        target: &yu_model::expr::LValue,
        cells: Vec<Vec<u8>>,
        cmd: &str,
    ) -> Result<(), VmError> {
        let var = self.canonical_var(target.var);
        let Some((ty, dims)) = self.var_shape(var) else {
            self.report(diag::recoverable(
                code::rt::VAR_UNDECLARED,
                Boundary::Script,
                format!("{cmd} target not declared: {}", var.display()),
            ));
            return Ok(());
        };
        if ty != yu_model::value::ElemType::Str {
            self.report(diag::recoverable(
                code::rt::VAR_TYPE,
                Boundary::Script,
                format!(
                    "{cmd} target {} is not a string variable (official 0x43f0d8 checks the type and errors)",
                    var.display()
                ),
            ));
            return Ok(());
        }
        let capacity = dims.iter().copied().product::<usize>().max(1);
        let total = cells.len();

        for (i, cell) in cells.into_iter().enumerate() {
            if i >= capacity {
                self.report(diag::recoverable(
                    code::rt::CSV,
                    Boundary::Script,
                    format!(
                        "{cmd} cell count {total} exceeds the LET capacity {capacity} (official grows it; the kernel keeps fixed dimension lengths and ignores the rest)"
                    ),
                ));
                break;
            }
            let indices = flat_indices(&dims, i);
            let lv = yu_model::expr::LValue {
                var,
                indices: indices.into_iter().collect(),
            };
            self.write_target_owned(st, &lv, Value::Str(cell))?;
        }
        Ok(())
    }

    pub(crate) fn op_csvinfo(&mut self, st: &ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let names: &[String] = &cmd.param_names;

        let has_line = names.iter().any(|p| p == "LINE");
        let mut file: Option<Vec<u8>> = None;
        let mut size = false;
        let mut data = false;
        let mut line: Option<i64> = None;
        let mut target: Option<yu_model::expr::LValue> = None;
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let name = names.get(usize::from(w.rec.kind)).map(String::as_str).unwrap_or("");

            match name {
                "LET" => target = Some(self.eval_lvalue_window(st, w)?),
                "FILE" => {
                    if let Ok(v) = self.eval_window(st, w)
                        && let Value::Str(bytes) = v
                    {
                        file = Some(bytes);
                    }
                }
                "SIZE" => {
                    if let Ok(v) = self.eval_window(st, w) {
                        size = v.as_f64().map(|n| n != 0.0).unwrap_or(false);
                    }
                }
                "DATA" => {
                    if let Ok(v) = self.eval_window(st, w) {
                        data = v.as_f64().map(|n| n != 0.0).unwrap_or(false);
                    }
                }
                "LINE" => {
                    if let Ok(v) = self.eval_window(st, w) {
                        line = v.as_int();
                    }
                }
                _ => {
                    let _ = self.eval_window(st, w);
                }
            }
        }

        if !size && !data && !(has_line && line.is_some()) {
            return Ok(StepOutcome::Continue);
        }
        let Some(path) = file else {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                format!(
                    "CSVINFO missing the FILE argument ({})",
                    if data { "DATA" } else { "SIZE" }
                ),
            ));
            return Ok(StepOutcome::Continue);
        };
        let Some(target) = target else {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "CSVINFO missing the LET argument".to_string(),
            ));
            return Ok(StepOutcome::Continue);
        };
        let Some(bytes) = self.open_asset(&path) else {
            self.report(diag::recoverable(
                code::rt::CSV,
                Boundary::Script,
                format!(
                    "CSVINFO file `{}` unreadable (official fopen failure ⇒ returns -1 and yields this frame)",
                    String::from_utf8_lossy(&path)
                ),
            ));
            return Ok(StepOutcome::Yield);
        };
        if data {
            let cells = parse_csv_cells(&bytes, self.script_codec);
            self.write_csv_cells(st, &target, cells, "CSVINFO[DATA]")?;
        }
        if size {
            let count = if has_line {
                count_csv_cells_0466(&bytes, self.script_codec, line)
            } else {
                count_csv_cells(&bytes, self.script_codec)
            };
            self.write_target(st, &target, &Value::Int(count as i64))?;
        } else if has_line && line.is_some() {
            let lines = csv_line_count_0466(&bytes);
            self.write_target(st, &target, &Value::Int(lines as i64))?;
        }
        Ok(StepOutcome::Continue)
    }
}

pub fn count_csv_cells_0466(bytes: &[u8], codec: yu_format::Codec, line: Option<i64>) -> usize {
    let target = line.filter(|n| *n > 0);
    let mut count = 0usize;
    let mut pos = 0usize;
    let mut in_double = false;
    let mut in_single = false;
    let mut seen = false;
    let mut cur = 1i64;
    let hit = |ln: i64| target.is_none_or(|t| t == ln);
    while pos < bytes.len() {
        let ch = bytes[pos];
        if ch == b',' && !in_double && !in_single {
            if hit(cur) {
                count += 1;
            }
            pos += 1;
            seen = true;
            continue;
        }
        if ch == b'\r' || ch == b'\n' {
            let advance = if ch == b'\r' && bytes.get(pos + 1) == Some(&b'\n') {
                2
            } else {
                1
            };
            if seen && hit(cur) {
                count += 1;
            }
            pos += advance;
            in_double = false;

            seen = false;
            cur += 1;
            continue;
        }
        if ch == b'"' {
            in_double = !in_double;
            pos += 1;
            continue;
        }
        if ch == b'\'' {
            in_single = !in_single;
            pos += 1;
            continue;
        }
        if !in_double && !in_single && !seen && (ch == b' ' || ch == b'\t') {
            pos += 1;
            continue;
        }
        pos += codec.char_len_at(bytes, pos);
        seen = true;
    }
    if seen && hit(cur) {
        count += 1;
    }
    count
}

pub fn count_csv_cells(bytes: &[u8], codec: yu_format::Codec) -> usize {
    let mut count = 0usize;
    let mut pos = 0usize;
    let mut in_double = false;
    let mut in_single = false;
    let mut seen = false;
    while pos < bytes.len() {
        let ch = bytes[pos];
        if ch == b',' && !in_double && !in_single {
            count += 1;
            pos += 1;
            seen = true;
            continue;
        }
        if ch == b'\r' || ch == b'\n' {
            let advance = if ch == b'\r' && bytes.get(pos + 1) == Some(&b'\n') {
                2
            } else {
                1
            };
            if seen {
                count += 1;
            }
            pos += advance;
            in_double = false;

            seen = false;
            continue;
        }
        if ch == b'"' {
            in_double = !in_double;
            pos += 1;
            continue;
        }
        if ch == b'\'' {
            in_single = !in_single;
            pos += 1;
            continue;
        }
        if !in_double && !in_single && !seen && (ch == b' ' || ch == b'\t') {
            pos += 1;
            continue;
        }
        pos += codec.char_len_at(bytes, pos);
        seen = true;
    }
    count
}

pub fn parse_csv_cells(bytes: &[u8], codec: yu_format::Codec) -> Vec<Vec<u8>> {
    parse_csv_cells_lined(bytes, codec)
        .into_iter()
        .map(|(_, cell)| cell)
        .collect()
}

pub fn parse_csv_cells_lined(bytes: &[u8], codec: yu_format::Codec) -> Vec<(u32, Vec<u8>)> {
    let mut buf = Vec::with_capacity(bytes.len() + 2);
    buf.extend_from_slice(bytes);
    buf.extend_from_slice(b"\r\n");
    let mut cells = Vec::new();
    let mut pos = 0usize;
    let mut field_start = 0usize;
    let mut in_double = false;
    let mut in_single = false;
    let mut seen_nonspace = false;
    let mut empty = true;
    let mut saw_comma = false;
    let mut line = 1u32;
    while pos < buf.len() {
        let ch = buf[pos];
        if ch == b',' && !in_double && !in_single {
            cells.push((line, buf[field_start..pos].to_vec()));
            pos += 1;
            field_start = pos;
            seen_nonspace = false;
            empty = false;
            saw_comma = true;
            continue;
        }
        if ch == b'\r' || ch == b'\n' {
            let advance = if ch == b'\r' && buf.get(pos + 1) == Some(&b'\n') {
                2
            } else {
                1
            };
            if saw_comma {
                cells.push((line, buf[field_start..pos].to_vec()));
            } else if empty {
                cells.push((line, Vec::new()));
            }
            pos += advance;
            field_start = pos;
            in_double = false;

            seen_nonspace = false;
            empty = true;
            saw_comma = false;
            line += 1;
            continue;
        }
        if ch == b'"' {
            in_double = !in_double;
            pos += 1;
            continue;
        }
        if ch == b'\'' {
            in_single = !in_single;
            pos += 1;
            continue;
        }
        if !in_double && !in_single && !seen_nonspace && (ch == b' ' || ch == b'\t') {
            pos += 1;
            field_start = pos;
            continue;
        }
        pos += codec.char_len_at(&buf, pos);
        seen_nonspace = true;
        empty = false;
    }
    cells
}

pub fn csv_line_count_0466(bytes: &[u8]) -> usize {
    let mut lines = 1usize;
    let mut pos = 0usize;
    while pos < bytes.len() {
        match bytes[pos] {
            b'\r' => {
                pos += if bytes.get(pos + 1) == Some(&b'\n') { 2 } else { 1 };
                lines += 1;
            }
            b'\n' => {
                pos += 1;
                lines += 1;
            }
            _ => pos += 1,
        }
    }
    lines
}

fn flat_indices(dims: &[usize], flat: usize) -> Vec<i64> {
    if dims.is_empty() {
        return Vec::new();
    }
    let mut idx = vec![0i64; dims.len()];
    let mut rest = flat;
    for k in (0..dims.len()).rev() {
        let dim = dims[k].max(1);
        idx[k] = (rest % dim) as i64;
        rest /= dim;
    }
    idx
}
