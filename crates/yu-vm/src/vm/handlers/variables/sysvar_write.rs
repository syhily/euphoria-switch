use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;
use crate::vm::handlers::char_ops::into_str_bytes;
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
        Ok(None)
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
