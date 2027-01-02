use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::expr::LValue;
use yu_model::value::ElemType;
use yu_model::value::Value;

use crate::task::StepOutcome;
use crate::vm::Cmd;
use crate::vm::ExecState;
use crate::vm::Vm;
use crate::vm::VmError;

impl Vm {
    pub(crate) fn op_systeminfo(&mut self, st: &ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let mut target: Option<yu_model::expr::LValue> = None;
        let mut no: Option<i64> = None;
        let mut want = [false; 4];

        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            match w.rec.kind {
                5 => target = Some(self.eval_lvalue_window(st, w)?),
                4 => {
                    no = self.eval_window(st, w)?.as_int();
                }
                0..=3 => {
                    let v = self.eval_window(st, w)?;
                    want[w.rec.kind as usize] = v.as_int().unwrap_or(0) != 0;
                }
                _ => {}
            }
        }
        let count = self.tables().boot.scripts.len() as i64;
        let mut answers: Vec<Value> = Vec::new();
        if want[1] {
            answers.push(Value::Int(count));
        }
        if want[2] {
            let n = match no {
                Some(n) if n >= 1 && n <= count => self
                    .tables()
                    .boot
                    .scripts
                    .text_count((n - 1) as u16)
                    .map_or(0, |c| c as i64),
                _ => 0,
            };
            answers.push(Value::Int(n));
        }
        if want[0] {
            let name = match no {
                Some(n) if n >= 1 && n <= count => self
                    .tables()
                    .boot
                    .scripts
                    .path_of((n - 1) as u16)
                    .map_or_default(|p| p.to_vec()),
                _ => Vec::new(),
            };
            answers.push(Value::Str(name));
        }
        if want[3] {
            answers.push(Value::Int(0));
        }
        if let Some(t) = target {
            for v in &answers {
                self.write_target(st, &t, v)?;
            }
        }
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn op_reginfo(&mut self, st: &ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let params = std::rc::Rc::clone(&cmd.param_names);
        let mut key: Option<Vec<u8>> = None;
        let mut name: Option<Vec<u8>> = None;
        let mut target: Option<LValue> = None;
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let pname = params.get(usize::from(w.rec.kind)).map_or("", String::as_str);

            match pname {
                "KEY" => {
                    if let Value::Str(s) = self.eval_window(st, w)? {
                        key = Some(s);
                    }
                }
                "NAME" => {
                    if let Value::Str(s) = self.eval_window(st, w)? {
                        name = Some(s);
                    }
                }
                "LET" => target = Some(self.eval_lvalue_window(st, w)?),

                _other => {}
            }
        }

        let Some(target) = target else {
            return Ok(StepOutcome::Continue);
        };
        let ty = self.var_shape(target.var).map_or(ElemType::Int, |(t, _)| t);

        let default = match ty {
            ElemType::Int => Value::Int(0),
            ElemType::Float => Value::Float(0.0),
            ElemType::Str => Value::Str(Vec::new()),
        };

        let Some(mut key) = key else {
            self.write_target(st, &target, &default)?;
            return Ok(StepOutcome::Continue);
        };
        for b in &mut key {
            if *b == b'/' {
                *b = b'\\';
            }
        }
        const HIVES: &[(&[u8], &str)] = &[
            (b"HKEY_CLASSES_ROOT\\", "HKEY_CLASSES_ROOT"),
            (b"HKEY_CURRENT_USER\\", "HKEY_CURRENT_USER"),
            (b"HKEY_LOCAL_MACHINE\\", "HKEY_LOCAL_MACHINE"),
            (b"HKEY_USERS\\", "HKEY_USERS"),
            (b"HKEY_PERFORMANCE_DATA\\", "HKEY_PERFORMANCE_DATA"),
            (b"HKEY_CURRENT_CONFIG\\", "HKEY_CURRENT_CONFIG"),
            (b"HKEY_DYN_DATA\\", "HKEY_DYN_DATA"),
        ];
        let matched = HIVES.iter().find_map(|(prefix, hive)| {
            (key.len() >= prefix.len() && key[..prefix.len()].eq_ignore_ascii_case(prefix))
                .then_some((*hive, prefix.len()))
        });

        let Some((hive, prefix_len)) = matched else {
            return Ok(StepOutcome::Continue);
        };
        let subkey = &key[prefix_len..];
        let value = self
            .hosts
            .registry_host
            .as_mut()
            .and_then(|h| h.read_value(hive, subkey, name.as_deref()));
        match value {
            None => self.write_target(st, &target, &default)?,
            Some(yu_model::event::RegistryValue::String(bytes)) => {
                if ty == ElemType::Str {
                    self.write_target(st, &target, &Value::Str(bytes))?;
                }
            }
            Some(yu_model::event::RegistryValue::Dword(raw)) => {
                if ty == ElemType::Str {
                    let mut bytes = raw.to_le_bytes().to_vec();
                    if let Some(nul) = bytes.iter().position(|&b| b == 0) {
                        bytes.truncate(nul);
                    }
                    self.write_target(st, &target, &Value::Str(bytes))?;
                }
            }
        }
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn op_labelinfo(&mut self, st: &ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let mut target: Option<LValue> = None;
        let mut name: Option<Vec<u8>> = None;
        let mut exist = false;
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            match w.rec.kind {
                0 => {
                    if let Value::Str(b) = self.eval_window(st, w)? {
                        name = Some(b);
                    }
                }

                1 => target = Some(self.eval_lvalue_window(st, w)?),
                2 => exist = self.eval_window(st, w)?.as_int().unwrap_or(0) != 0,
                _ => {}
            }
        }
        if exist && let (Some(name), Some(t)) = (name, target) {
            let found = i64::from(self.find_label_target(&name).is_some());
            let var = self.canonical_var(t.var);
            if t.indices.is_empty()
                && var.id >= self.env.sys_count
                && var.space == yu_model::value::VarSpace::At
                && self.store.write_scalar_int_op(var, 0, found)
            {
                return Ok(StepOutcome::Continue);
            }
            self.write_target(st, &t, &Value::Int(found))?;
        }
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn apply_system_screen(&mut self, st: &ExecState, cmd: &Cmd) {
        let names: &[String] = &cmd.param_names;
        let mut sx: Option<i64> = None;
        let mut sy: Option<i64> = None;
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let name = names.get(usize::from(w.rec.kind)).map_or("", String::as_str);
            match name {
                "SX" | "SY" => match self.eval_window(st, w) {
                    Ok(v) => {
                        if name == "SX" {
                            sx = v.as_int();
                        } else {
                            sy = v.as_int();
                        }
                    }
                    Err(d) => self.report(d),
                },
                "BACKGROUNDEXEC" => {
                    if let Ok(v) = self.eval_window(st, w)
                        && let Some(n) = v.as_int()
                    {
                        self.settings.background_exec = n != 0;
                    }
                }
                "SCREENSAVER" => {
                    if let Ok(v) = self.eval_window(st, w)
                        && let Some(n) = v.as_int()
                    {
                        self.settings.screensaver_allowed = n != 0;
                    }
                }
                _ => {}
            }
        }
        let (Some(sx), Some(sy)) = (sx, sy) else {
            return;
        };
        if sx <= 0 || sy <= 0 {
            return;
        }
        let (width, height) = (sx as u32, sy as u32);
        if self.screens.screen() == (width, height) {
            return;
        }
        self.screens.set_screen(width, height);
        self.report(diag::verbose(
            code::rt::SYSTEM_TRACE,
            Boundary::Script,
            format!("SYSTEM[SX={width} SY={height}]: the engine screen size was updated (backbuffer rebuild belongs to the host)"),
        ));
    }
}
