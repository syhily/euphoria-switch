use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::value::ElemType;
use yu_model::value::Value;
use yu_model::value::VarSpace;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;
use crate::vm::handlers::char_ops::into_str_bytes;
use crate::vm::handlers::variables::assign::compound;
use crate::vm::handlers::variables::writable_pad_name;

impl Vm {
    pub(super) fn assign_system_var(
        &mut self,
        st: &ExecState,
        lval: &yu_model::expr::LValue,
        cmd: &Cmd,
    ) -> Result<Option<StepOutcome>, VmError> {
        let key_code = self.binding().key_code_of_id(lval.var.id);
        let name: String = self
            .sysvars()
            .get(lval.var.id)
            .map(|d| d.name.clone())
            .unwrap_or_default();

        if let Some(done) = self.assign_input_sysvar(st, lval, cmd, &name, key_code)? {
            return Ok(Some(done));
        }
        if let Some(done) = self.assign_pad_or_text_sysvar(st, lval, cmd, &name)? {
            return Ok(Some(done));
        }
        self.assign_extension_sysvar(st, lval, cmd, &name)
    }

    fn assign_input_sysvar(
        &mut self,
        st: &ExecState,
        lval: &yu_model::expr::LValue,
        cmd: &Cmd,
        name: &str,
        key_code: Option<u16>,
    ) -> Result<Option<StepOutcome>, VmError> {
        if let Some(code) = key_code {
            let rhs = self.eval_window(st, &cmd.windows[1])?;
            let v = rhs.as_int().unwrap_or(0);
            self.input_state_mut().set_counter_code(i64::from(code), v);
            return Ok(Some(StepOutcome::Continue));
        }

        if button_family_rest(name).is_some() {
            let button_name = name.trim_start_matches('_');
            let rhs = self.eval_window(st, &cmd.windows[1])?;
            let v = rhs.to_int_lossy();
            self.input_state_mut().set_counter(button_name, v);
            return Ok(Some(StepOutcome::Continue));
        }

        if name == "_INP" {
            let rhs = self.eval_window(st, &cmd.windows[1])?;
            let v = rhs.as_int().unwrap_or(0);

            let code = lval.indices.first().copied().unwrap_or(0);

            self.input_state_mut().set_counter_code(code, v);
            return Ok(Some(StepOutcome::Continue));
        }

        if name == "_KEYLAST" || name == "_MOUSELAST" {
            let rhs = self.eval_window(st, &cmd.windows[1])?;
            let v = rhs.as_int().unwrap_or(0);

            self.input_state_mut().set_last(name == "_KEYLAST", v);
            return Ok(Some(StepOutcome::Continue));
        }

        if name == "_MENUCODE" {
            let rhs = self.eval_window(st, &cmd.windows[1])?;
            let v = rhs.as_int().unwrap_or(0);
            self.set_menu_code(v);
            return Ok(Some(StepOutcome::Continue));
        }
        if name == "_WINDOW_EXEC_MAX"
            || name == "_WINDOW_EXEC_MIN"
            || name == "_WINDOW_EXEC_CLOSE"
            || name == "_WINDOW_EXEC_CAPTION"
        {
            let rhs = self.eval_window(st, &cmd.windows[1])?;
            let v = rhs.as_int().unwrap_or(0);
            let which = name.rsplit('_').next().unwrap_or("");
            self.set_window_exec(which, v);
            return Ok(Some(StepOutcome::Continue));
        }
        Ok(None)
    }

    fn assign_pad_or_text_sysvar(
        &mut self,
        st: &ExecState,
        lval: &yu_model::expr::LValue,
        cmd: &Cmd,
        name: &str,
    ) -> Result<Option<StepOutcome>, VmError> {
        if name == "_TEXT" {
            let rhs = self.eval_window(st, &cmd.windows[1])?;
            let bytes = into_str_bytes(rhs)?;
            self.set_text(bytes);
            return Ok(Some(StepOutcome::Continue));
        }

        if name == "_TEXT_FLAG" {
            let rhs = self.eval_window(st, &cmd.windows[1])?;
            let bytes = into_str_bytes(rhs)?;
            self.set_text_flags(bytes);
            return Ok(Some(StepOutcome::Continue));
        }

        if name.starts_with("_CODE_") {
            let rhs = self.eval_window(st, &cmd.windows[1])?;
            let v = rhs.as_int().unwrap_or(0);
            let id = lval.var.id;
            self.input_state_mut().set_code(id, v);
            return Ok(Some(StepOutcome::Continue));
        }

        if writable_pad_name(name) {
            let is_num = name.starts_with("_PADNUM_");
            let base = name
                .strip_prefix("_PADNUM_")
                .or_else(|| name.strip_prefix("_PAD_"))
                .unwrap_or("");
            let idx: Vec<i64> = lval.indices.iter().copied().collect();
            let code = match (base, idx.as_slice()) {
                ("UP", [n]) | ("DOWN", [n]) | ("LEFT", [n]) | ("RIGHT", [n]) => {
                    let dir = match base {
                        "UP" => 0,
                        "DOWN" => 1,
                        "LEFT" => 2,
                        _ => 3,
                    };
                    yu_model::input::pad_dir_code(dir, *n)
                }
                ("BUTTON", [n, m]) => yu_model::input::pad_button_code(*n, *m),
                _ => {
                    return Err(diag::fatal(
                        code::rt::SYSVAR_WRITE,
                        Boundary::Script,
                        format!("{name}: write index shape mismatch"),
                    )
                    .into());
                }
            };
            let rhs = self.eval_window(st, &cmd.windows[1])?;
            let v = rhs.as_int().unwrap_or(0);
            self.input_state_mut().set_pad_counter(code, v, is_num);
            return Ok(Some(StepOutcome::Continue));
        }
        Ok(None)
    }

    fn assign_extension_sysvar(
        &mut self,
        st: &ExecState,
        lval: &yu_model::expr::LValue,
        cmd: &Cmd,
        name: &str,
    ) -> Result<Option<StepOutcome>, VmError> {
        if self.extensions.is_none() {
            return Ok(None);
        }
        if name == "_DROPFILE_NUM" {
            let rhs = self.eval_window(st, &cmd.windows[1])?;

            self.note_lossy_int_rhs("_DROPFILE_NUM", &rhs);
            let v = rhs.to_int_lossy();
            if let Some(state) = self.extensions.as_mut() {
                state.drop_file_num = v as i32;
            }
            return Ok(Some(StepOutcome::Continue));
        }

        if name == "_INT" {
            let (slot, index) = match lval.indices.as_slice() {
                [slot] => (*slot, 0i64),
                [slot, index] => (*slot, *index),
                _ => {
                    self.report(diag::recoverable(
                        code::rt::SYSVAR_WRITE,
                        Boundary::Script,
                        format!(
                            "_INT writes need 1..2 indices (slot[, element]); got {}",
                            lval.indices.len()
                        ),
                    ));
                    return Ok(Some(StepOutcome::Continue));
                }
            };

            if !(0..=i64::from(u16::MAX)).contains(&slot) {
                self.report(diag::recoverable(
                    code::rt::SYSVAR_WRITE,
                    Boundary::Script,
                    format!("_INT target slot {slot} exceeds the variable id width 0..={}", u16::MAX),
                ));
                return Ok(Some(StepOutcome::Continue));
            }
            let Some(var) = self.store().find_by_id(slot as u16, VarSpace::At) else {
                self.report(diag::recoverable(
                    code::rt::VAR_UNDECLARED,
                    Boundary::Script,
                    format!("_INT target variable @{slot} is not declared (official 0x1a6c6)"),
                ));
                return Ok(Some(StepOutcome::Continue));
            };
            let Some(shape) = self.store().slot(var) else {
                self.report(diag::recoverable(
                    code::rt::VAR_UNDECLARED,
                    Boundary::Script,
                    format!("_INT target variable @{slot} is not declared (official 0x1a6c6)"),
                ));
                return Ok(Some(StepOutcome::Continue));
            };
            if shape.ty != ElemType::Int {
                self.report(diag::recoverable(
                    code::rt::VAR_TYPE,
                    Boundary::Script,
                    format!("_INT target @{slot} is not an int (official 0x1a6c6)"),
                ));
                return Ok(Some(StepOutcome::Continue));
            }
            let scalar = shape.dims.is_empty();

            let write_index: &[i64] = if scalar {
                if index != 0 {
                    self.report(diag::recoverable(
                        code::rt::VAR_SHAPE,
                        Boundary::Script,
                        format!("_INT target @{slot} is a scalar; element index {index} out of bounds"),
                    ));
                    return Ok(Some(StepOutcome::Continue));
                }
                &[]
            } else {
                core::slice::from_ref(&index)
            };
            let rhs = self.eval_window(st, &cmd.windows[1])?;
            let cur = self.store().read(var, write_index).unwrap_or(Value::Int(0));
            let value = self.compound_int_rhs(cmd, "_INT", &rhs, &cur)?;
            self.store.write(var, write_index, &value)?;
            return Ok(Some(StepOutcome::Continue));
        }

        if name == "_PINT" {
            let Some(&n) = lval.indices.first() else {
                self.report(diag::recoverable(
                    code::rt::SYSVAR_WRITE,
                    Boundary::Script,
                    "_PINT write missing the parameter number (official missing-argument behavior not evidenced; no guessing)",
                ));
                return Ok(Some(StepOutcome::Continue));
            };
            if !(1..=16).contains(&n) {
                self.report(diag::recoverable(
                    code::rt::SYSVAR_WRITE,
                    Boundary::Script,
                    format!("_PINT parameter number {n} outside 1..16"),
                ));
                return Ok(Some(StepOutcome::Continue));
            }
            if lval.indices.len() > 1 {
                self.report(diag::recoverable(
                    code::rt::SYSVAR_WRITE,
                    Boundary::Script,
                    format!(
                        "_PINT writes accept exactly one parameter number; got {} indices",
                        lval.indices.len()
                    ),
                ));
                return Ok(Some(StepOutcome::Continue));
            }
            let idx = (n - 1) as usize;
            let task = self.current_task().to_string();
            let frame = self
                .extensions
                .as_ref()
                .and_then(|s| s.gosub_frames.get(&task))
                .and_then(|f| f.last());
            let Some(frame) = frame else {
                self.report(diag::recoverable(
                    code::rt::SYSVAR_WRITE,
                    Boundary::Script,
                    "_PINT write outside a GOSUB frame (official 0x18b1e)",
                ));
                return Ok(Some(StepOutcome::Continue));
            };
            let cur = frame.args_int[idx].clone().unwrap_or(Value::Int(0));
            let rhs = self.eval_window(st, &cmd.windows[1])?;
            let value = self.compound_int_rhs(cmd, "_PINT", &rhs, &cur)?;
            if let Some(state) = self.extensions.as_mut()
                && let Some(frame) = state.gosub_frames.get_mut(&task).and_then(|f| f.last_mut())
            {
                frame.args_int[idx] = Some(value);
            }
            return Ok(Some(StepOutcome::Continue));
        }
        Ok(None)
    }

    fn compound_int_rhs(&mut self, cmd: &Cmd, name: &str, rhs: &Value, cur: &Value) -> Result<Value, VmError> {
        self.note_lossy_int_rhs(name, rhs);
        let rhs = Value::Int(rhs.to_int_lossy());
        let op = (cmd.windows[0].rec.slot >> 8) as u8;
        if op == 0 { Ok(rhs) } else { Ok(compound(op, cur, &rhs)?) }
    }
}

fn button_family_rest(name: &str) -> Option<&str> {
    let rest = name.strip_prefix("_KEY_").or_else(|| name.strip_prefix("_MOUSE_"))?;
    let excluded = matches!(rest, "LAST" | "X" | "Y")
        || rest
            .strip_suffix(['0', '1', '2', '3'])
            .map(|base| matches!(base, "X" | "Y"))
            .unwrap_or(false)
        || rest.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(true);
    (!excluded).then_some(rest)
}
