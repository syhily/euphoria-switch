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

        let cells = parse_csv_cells(&bytes, self.script_codec);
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

        let mut file: Option<Vec<u8>> = None;
        let mut size = false;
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
                _ => {
                    let _ = self.eval_window(st, w);
                }
            }
        }

        if !size {
            return Ok(StepOutcome::Continue);
        }
        let Some(path) = file else {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "CSVINFO missing FILE",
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
                format!("CSVINFO file `{}` unreadable", String::from_utf8_lossy(&path)),
            ));
            return Ok(StepOutcome::Yield);
        };
        let count = count_csv_cells(&bytes, self.script_codec);
        self.write_target(st, &target, &Value::Int(count as i64))?;
        Ok(StepOutcome::Continue)
    }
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
            seen = false;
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
            in_single = false;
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
    parse_csv_cells_inner(bytes, codec)
}

fn parse_csv_cells_inner(bytes: &[u8], codec: yu_format::Codec) -> Vec<Vec<u8>> {
    let mut buf = Vec::with_capacity(bytes.len() + 2);
    buf.extend_from_slice(bytes);
    buf.extend_from_slice(b"\r\n");
    let mut cells: Vec<Vec<u8>> = Vec::new();
    let mut pos = 0usize;
    let mut field_start = 0usize;
    let mut in_double = false;
    let mut in_single = false;
    let mut seen_nonspace = false;
    let mut empty = true;
    let mut saw_comma = false;
    while pos < buf.len() {
        let ch = buf[pos];
        if ch == b',' && !in_double && !in_single {
            cells.push(buf[field_start..pos].to_vec());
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
                cells.push(buf[field_start..pos].to_vec());
            } else if empty {
                cells.push(Vec::new());
            }
            pos += advance;
            field_start = pos;
            in_double = false;

            seen_nonspace = false;
            empty = true;
            saw_comma = false;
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
