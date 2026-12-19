use yu_diag::Boundary;

use crate::code;
use crate::diag;
use crate::task::StepOutcome;
use crate::value::Value;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;
use crate::vm::handlers::helpers::count_csv_cells;
use crate::vm::handlers::helpers::count_csv_cells_0466;
use crate::vm::handlers::helpers::csv_line_count_0466;
use crate::vm::handlers::helpers::flat_indices;
use crate::vm::handlers::helpers::parse_csv_cells;
use crate::vm::handlers::helpers::parse_csv_cells_lined;
impl Vm {
    pub(crate) fn op_csv(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let names: &[String] = &cmd.param_names;
        let mut file: Option<Vec<u8>> = None;
        let mut target: Option<crate::expr::LValue> = None;
        let mut line: Option<i64> = None;
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let name = names.get(usize::from(w.rec.kind)).map(String::as_str).unwrap_or("");

            match name {
                "LET" => target = Some(self.eval_lvalue_window(st, w)?),
                "FILE" => {
                    if let Ok(v) = self.eval_window(st, w) {
                        if let Value::Str(bytes) = v {
                            file = Some(bytes);
                        }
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
        target: &crate::expr::LValue,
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
        if ty != crate::value::ElemType::Str {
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
            let lv = crate::expr::LValue {
                var,
                indices: indices.into_iter().collect(),
            };
            self.write_target_owned(st, &lv, Value::Str(cell))?;
        }
        Ok(())
    }

    pub(crate) fn op_csvinfo(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let names: &[String] = &cmd.param_names;

        let has_line = names.iter().any(|p| p == "LINE");
        let mut file: Option<Vec<u8>> = None;
        let mut size = false;
        let mut data = false;
        let mut line: Option<i64> = None;
        let mut target: Option<crate::expr::LValue> = None;
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let name = names.get(usize::from(w.rec.kind)).map(String::as_str).unwrap_or("");

            match name {
                "LET" => target = Some(self.eval_lvalue_window(st, w)?),
                "FILE" => {
                    if let Ok(v) = self.eval_window(st, w) {
                        if let Value::Str(bytes) = v {
                            file = Some(bytes);
                        }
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
