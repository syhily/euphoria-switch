use super::*;

impl Vm {
    pub(super) fn op_systeminfo(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let mut target: Option<crate::expr::LValue> = None;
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
                    .map(|c| c as i64)
                    .unwrap_or(0),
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
                    .map(|p| p.to_vec())
                    .unwrap_or_default(),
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

    pub(super) fn op_input(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let vals = self.named_command_values(st, cmd)?;
        let get = |name: &str| -> Option<&Value> {
            vals.iter()
                .rev()
                .find(|(_, n, _)| *n == name)
                .map(|(_, _, v)| v)
        };
        let flag = |name: &str| get(name).and_then(|v| v.as_int()).map(|v| v != 0);
        self.input
            .apply_input(flag("KEY"), flag("PAD"), flag("MOUSE"));
        self.emit_domain_from_values("INPUT", Domain::System, vals);
        Ok(StepOutcome::Continue)
    }

    pub(super) fn op_mouse(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let vals = self.named_command_values(st, cmd)?;
        let get = |name: &str| -> Option<&Value> {
            vals.iter()
                .rev()
                .find(|(_, n, _)| *n == name)
                .map(|(_, _, v)| v)
        };
        let int = |name: &str| get(name).and_then(|v| v.as_int());
        let id = match get("ID") {
            Some(Value::Str(bytes)) => Some(bytes.as_slice()),
            _ => None,
        };
        self.input.apply_mouse(
            int("MODE"),
            int("TIME"),
            int("MOVE"),
            int("CLICK"),
            int("WHEEL"),
            int("CURSOR"),
            int("X"),
            int("Y"),
            int("HX"),
            int("HY"),
            id,
        );
        self.emit_domain_from_values("MOUSE", Domain::System, vals);
        Ok(StepOutcome::Continue)
    }

    pub(super) fn op_clipact(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let params = std::rc::Rc::clone(&cmd.param_names);
        let mut text_present = false;
        let mut set: Option<Vec<u8>> = None;
        let mut args: Vec<ArgValue> = Vec::new();
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let pname = params
                .get(usize::from(w.rec.kind))
                .map(String::as_str)
                .unwrap_or("");
            match pname {
                "TEXT" => {
                    text_present = true;
                    if let Ok(v) = self.eval_window(st, w) {
                        args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                "SET" => {
                    let v = self.eval_window(st, w)?;
                    let Value::Str(bytes) = v else {
                        return Err(diag::unimplemented(
                            code::rt::VAR_TYPE,
                            Boundary::Script,
                            "the CLIPACT[SET] expression is not a string (type coercion not evidenced; DIV-RT-045)"
                                .to_string(),
                        )
                        .into());
                    };
                    args.push(ArgValue::new(w.rec.kind, Value::Str(bytes.clone())));
                    set = Some(bytes);
                }
                other => {
                    return Err(diag::unimplemented(
                        code::rt::CMD_UNIMPLEMENTED,
                        Boundary::Script,
                        format!("CLIPACT argument {other} does not appear in the official handler; DIV-RT-045"),
                    )
                    .into())
                }
            }
        }

        if !text_present || set.is_none() {
            return Ok(StepOutcome::Continue);
        }
        self.clipboard = set.unwrap_or_default();
        self.emit_domain(Domain::System, "CLIPACT", args);
        Ok(StepOutcome::Continue)
    }

    pub(super) fn op_clipinfo(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let params = std::rc::Rc::clone(&cmd.param_names);
        let mut text_present = false;
        let mut target: Option<crate::expr::LValue> = None;
        let mut args: Vec<ArgValue> = Vec::new();
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let pname = params
                .get(usize::from(w.rec.kind))
                .map(String::as_str)
                .unwrap_or("");
            match pname {
                "TEXT" => {
                    text_present = true;
                    if let Ok(v) = self.eval_window(st, w) {
                        args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                "LET" => target = Some(self.eval_lvalue_window(st, w)?),
                other => {
                    return Err(diag::unimplemented(
                        code::rt::CMD_UNIMPLEMENTED,
                        Boundary::Script,
                        format!("CLIPINFO argument {other} does not appear in the official handler; DIV-RT-045"),
                    )
                    .into())
                }
            }
        }
        self.emit_domain(Domain::System, "CLIPINFO", args);

        if !text_present {
            return Ok(StepOutcome::Continue);
        }
        let Some(target) = target else {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "CLIPINFO[TEXT] missing the LET target".to_string(),
            ));
            return Ok(StepOutcome::Continue);
        };
        let filtered: Vec<u8> = self
            .clipboard
            .iter()
            .copied()
            .filter(|b| *b >= 0x20)
            .collect();
        self.write_target(st, &target, &Value::Str(filtered))?;
        Ok(StepOutcome::Continue)
    }

    pub(super) fn op_reginfo(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let params = std::rc::Rc::clone(&cmd.param_names);
        let mut key: Option<Vec<u8>> = None;
        let mut name: Option<Vec<u8>> = None;
        let mut target: Option<LValue> = None;
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let pname = params
                .get(usize::from(w.rec.kind))
                .map(String::as_str)
                .unwrap_or("");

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
        let ty = self
            .var_shape(target.var)
            .map(|(t, _)| t)
            .unwrap_or(ElemType::Int);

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
            .registry_host
            .as_mut()
            .and_then(|h| h.read_value(hive, subkey, name.as_deref()));
        match value {
            None => self.write_target(st, &target, &default)?,
            Some(crate::event::RegistryValue::String(bytes)) => {
                if ty == ElemType::Str {
                    self.write_target(st, &target, &Value::Str(bytes))?;
                }
            }
            Some(crate::event::RegistryValue::Dword(raw)) => {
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

    pub(super) fn op_error(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let params = std::rc::Rc::clone(&cmd.param_names);
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let pname = params
                .get(usize::from(w.rec.kind))
                .map(String::as_str)
                .unwrap_or("");
            let v = self.eval_window(st, w)?;
            let Some(rest) = pname.strip_prefix("COM_") else {
                continue;
            };
            let Some(opcode) = self.tables().boot.yscm.index_of(rest) else {
                continue;
            };
            let value = v.as_int().unwrap_or(0) as u8;
            if let Some(slot) = self.command_enable.get_mut(opcode) {
                *slot = value;
            }
        }
        Ok(StepOutcome::Continue)
    }

    #[allow(dead_code)]
    pub(super) fn param_names(&self, opcode: u8) -> Vec<String> {
        self.tables()
            .boot
            .yscm
            .command(opcode)
            .map(|c| c.params.iter().map(|p| p.name.clone()).collect())
            .unwrap_or_default()
    }

    pub(super) fn op_dialog(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let params: &[String] = &cmd.param_names;
        let mut caption = Vec::new();
        let mut text = Vec::new();
        let mut default_input = Vec::new();
        let mut let_target: Option<crate::expr::LValue> = None;
        let mut letstr_target: Option<crate::expr::LValue> = None;
        let mut okcancel = false;
        let mut yesno = false;
        let mut yesnocancel = false;
        let mut input = false;
        let mut input_limit = 0u32;
        let mut default_button = 0u8;
        let mut icon = crate::dialog::DialogIcon::None;

        let mut ignored_params: Vec<String> = Vec::new();
        let mut event_args: Vec<ArgValue> = Vec::new();
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let pname = params
                .get(usize::from(w.rec.kind))
                .map(String::as_str)
                .unwrap_or("");
            match pname {
                "CAPTION" | "STR" | "DEFSTR" => {
                    let v = self.eval_window(st, w)?;
                    let Value::Str(bytes) = v else {
                        return Err(diag::unimplemented(
                            code::rt::VAR_TYPE,
                            Boundary::Script,
                            format!(
                                "the DIALOG[{pname}] expression is not a string (type coercion not evidenced; DIV-RT-044)"
                            ),
                        )
                        .into());
                    };
                    event_args.push(ArgValue::new(w.rec.kind, Value::Str(bytes.clone())));
                    match pname {
                        "CAPTION" => caption = bytes,
                        "STR" => text = bytes,
                        _ => default_input = bytes,
                    }
                }
                "LET" | "LETSTR" => {
                    let lv = self.eval_lvalue_window(st, w)?;
                    if lv.var.id < self.sys_count {
                        return Err(diag::unimplemented(
                            code::rt::SYSVAR_WRITE,
                            Boundary::Script,
                            format!(
                                "DIALOG[{pname}] target is the system variable {} (write semantics not evidenced; DIV-RT-007)",
                                lv.var.display()
                            ),
                        )
                        .into());
                    }
                    if pname == "LET" {
                        let_target = Some(lv);
                    } else {
                        letstr_target = Some(lv);
                    }
                }

                "OK" => {}
                "OKCANCEL" => {
                    okcancel = true;
                    if let Ok(v) = self.eval_window(st, w) {
                        event_args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                "YESNO" => {
                    yesno = true;
                    if let Ok(v) = self.eval_window(st, w) {
                        event_args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                "YESNOCANCEL" => {
                    yesnocancel = true;
                    if let Ok(v) = self.eval_window(st, w) {
                        event_args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                "INPUT" => {
                    input = true;
                    if let Ok(v) = self.eval_window(st, w) {
                        event_args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                "INPUTLIMIT" => {
                    let v = self.eval_window(st, w)?;
                    let n = v.as_int().unwrap_or(0);
                    input_limit = n.max(0).min(i64::from(u32::MAX)) as u32;
                    event_args.push(ArgValue::new(w.rec.kind, v));
                }
                "DEFBUTTON" => {
                    let v = self.eval_window(st, w)?;

                    default_button = match v.as_int().unwrap_or(0) {
                        1..=3 => v.as_int().unwrap_or(0) as u8,
                        _ => 0,
                    };
                    event_args.push(ArgValue::new(w.rec.kind, v));
                }
                "ICON" => {
                    let v = self.eval_window(st, w)?;
                    icon = crate::dialog::DialogIcon::from_slot(v.as_int().unwrap_or(0));
                    event_args.push(ArgValue::new(w.rec.kind, v));
                }
                other => {
                    ignored_params.push(if other.is_empty() {
                        format!("@{}", w.rec.kind)
                    } else {
                        other.to_string()
                    });
                }
            }
        }

        self.emit_domain(Domain::System, "DIALOG", event_args);

        for target in [&let_target, &letstr_target].into_iter().flatten() {
            let var = self.canonical_var(target.var);
            if self.store.shape(var).is_none() {
                return Err(diag::unimplemented(
                    code::rt::VAR_UNDECLARED,
                    Boundary::Script,
                    format!("DIALOG write-back target not declared: {}", var.display()),
                )
                .into());
            }
        }
        if let Some(target) = &let_target {
            let var = self.canonical_var(target.var);
            if let Some(ElemType::Str) = self.store.shape(var).map(|s| s.0) {
                return Err(diag::fatal(
                    code::rt::VAR_TYPE,
                    Boundary::Script,
                    "DIALOG[LET] target must be a numeric variable (engine error 0x18b14)",
                )
                .into());
            }
        }
        if let Some(target) = &letstr_target {
            let var = self.canonical_var(target.var);
            match self.store.shape(var).map(|s| s.0) {
                Some(ElemType::Str) | None => {}
                Some(_) => {
                    return Err(diag::fatal(
                        code::rt::VAR_TYPE,
                        Boundary::Script,
                        "DIALOG[LETSTR] target must be a string variable (engine error 0x18b14)",
                    )
                    .into());
                }
            }
        }

        let buttons = if input {
            crate::dialog::DialogButtons::Ok
        } else if yesnocancel {
            crate::dialog::DialogButtons::YesNoCancel
        } else if yesno {
            crate::dialog::DialogButtons::YesNo
        } else if okcancel {
            crate::dialog::DialogButtons::OkCancel
        } else {
            crate::dialog::DialogButtons::Ok
        };

        let id = self.next_dialog_id;
        self.next_dialog_id = self.next_dialog_id.wrapping_add(1).max(1);
        let task = self.cur_task.clone();
        let codec = self.script_text_codec(st.script_id);
        self.dialogs.push(crate::dialog::DialogRequest {
            id,
            task,
            caption,
            text,
            buttons,
            default_button,
            icon,
            input,
            input_limit,
            default_input,
            let_target,
            letstr_target,
            ignored_params,
            codec,
        });
        Ok(StepOutcome::Yield)
    }

    pub(super) fn op_labelinfo(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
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
        if exist {
            if let (Some(name), Some(t)) = (name, target) {
                let found = self.find_label_target(&name).is_some();
                self.write_target(st, &t, &Value::Int(found as i64))?;
            }
        }
        Ok(StepOutcome::Continue)
    }

    pub(super) fn apply_system_screen(&mut self, st: &mut ExecState, cmd: &Cmd) {
        let names: &[String] = &cmd.param_names;
        let mut sx: Option<i64> = None;
        let mut sy: Option<i64> = None;
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let name = names
                .get(usize::from(w.rec.kind))
                .map(String::as_str)
                .unwrap_or("");
            if name != "SX" && name != "SY" {
                continue;
            }
            match self.eval_window(st, w) {
                Ok(v) => {
                    if name == "SX" {
                        sx = v.as_int();
                    } else {
                        sy = v.as_int();
                    }
                }
                Err(d) => self.report(d),
            }
        }
        let (Some(sx), Some(sy)) = (sx, sy) else {
            return;
        };
        if sx <= 0 || sy <= 0 {
            return;
        }
        let (width, height) = (sx as u32, sy as u32);
        if self.screen() == (width, height) {
            return;
        }
        self.set_screen(width, height);
        self.report(diag::verbose(
            code::rt::SYSTEM_TRACE,
            Boundary::Script,
            format!("SYSTEM[SX={width} SY={height}]: the engine screen size was updated (backbuffer rebuild belongs to the host)"),
        ));
    }
}

#[cfg(test)]
mod remaining_command_tests {
    use super::*;
    use crate::tables::YscmTable;
    use crate::test_evidence::{get, int, rows};
    use yu_format::yscm::{Arg, Command, CommandTable};

    const COMMANDS: [&str; 21] = [
        "S_INT",
        "S_FLT",
        "S_STR",
        "END",
        "SAVEEND",
        "MOVIEEND",
        "SOUNDEND",
        "SOUNDINFO",
        "MOVIE",
        "YMV",
        "MENU",
        "MENUINFO",
        "LABELINFO",
        "CLIPACT",
        "TRAY",
        "FILEACT",
        "ERROR",
        "FLASH",
        "FLASHINFO",
        "FLASHEND",
        "YMVEND",
    ];

    fn table_for(version: u32) -> Vec<HandlerKind> {
        let commands = (0..121u8)
            .map(|i| Command {
                name: COMMANDS
                    .get(usize::from(i))
                    .map_or_else(|| format!("X{i}"), <&str>::to_string)
                    .into(),
                argc: 0,
                args: Vec::<Arg>::new(),
            })
            .collect();
        let yscm = YscmTable::from_format(CommandTable {
            version,
            commands,
            messages: vec![Vec::new(); 37],
            key_table: Box::new([0u8; 256]),
        })
        .expect("synthetic yscm");
        build_handler_table(
            &yscm,
            &crate::semantics::SemanticProfile::from_yscm_version(version),
        )
    }

    /// `p2_remaining_commands_game.json` against the SDK run: the 22 commands no other suite
    /// executes (static declarations, END / SAVEEND, the `*END` commands, the `*INFO` queries,
    /// MENU, CLIPACT, TRAY, FILEACT, ERROR) run identically on the game build except three
    /// FILEACT call-site offsets (the 2014 handler body is laid out differently; the imports
    /// and their arguments agree); PRODUCT (command 99) and SYSTEMINFO (command 77) exist only in
    /// the 2014 table, where SYSTEMINFO reads the null task/script context object (recorded as an
    /// external read boundary). Every
    /// twin is a generator-verified handler address. The runtime facts the port models:
    /// S_INT / S_FLT / S_STR are the `xor eax,eax; ret` handler (`0x4905c0` / `0x445bf0`:
    /// return 0, no variable is touched) and route to `Noop` in both profiles; END sets the
    /// end flag (`0x7e05e8`) and RESTART the restart flag (`0x7e0284`) on top; LABELINFO
    /// writes 1 / 0 into LET only when EXIST is given; MOVIE[X,Y,SX,SY] stores the four
    /// rectangle globals.
    #[test]
    fn remaining_commands_match_on_both_builds() {
        let sdk = rows(include_str!(
            "../../../../../../reverse/evidence/p2_remaining_commands.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../../../reverse/evidence/p2_remaining_commands_game.flat.tsv"
        ));
        let diff = rows(include_str!(
            "../../../../../../reverse/evidence/p2_remaining_commands_game_diff.flat.tsv"
        ));
        for (path, _) in &game {
            assert!(
                path.starts_with("PRODUCT.")
                    || path.starts_with("SYSTEMINFO.")
                    || sdk.iter().any(|(k, _)| k == path),
                "{path}: the game run adds PRODUCT only"
            );
        }
        let documented = [
            ("FILEACT.FILE+DELETE.external.site_offset", 1275, 1229),
            ("FILEACT.FILE+EXEC.external.site_offset", 1904, 1858),
            ("FILEACT.FILE+EXEC2.external.site_offset", 1588, 1542),
        ];
        for (path, value) in &sdk {
            if path.starts_with("PRODUCT.") || path.starts_with("SYSTEMINFO.") {
                continue;
            }
            let twin = get(&game, path);
            if let Some((_, s, g)) = documented.iter().find(|(p, _, _)| p == path) {
                assert_eq!(int(value), *s, "{path} (SDK)");
                assert_eq!(int(twin), *g, "{path} (game)");
                continue;
            }
            assert_eq!(twin, value, "{path}");
        }
        assert_eq!(get(&diff, "identical_cases"), "20");
        assert_eq!(get(&diff, "compared_cases"), "21");
        assert_eq!(get(&diff, "differing_leaves"), "3");
        assert_eq!(
            get(&diff, "PRODUCT.skipped"),
            "\"2014-only command (the game table's appended command 99)\""
        );
        assert_eq!(
            get(&diff, "SYSTEMINFO.skipped"),
            "\"2014-only command (the game table's appended command 77)\""
        );
        for case in ["NO+LET+SCRIPTNUM", "NO+LET+TEXTNUM", "LET+SCRIPTFILE"] {
            assert_eq!(
                get(&game, &format!("SYSTEMINFO.{case}.external.fault")),
                "\"read\"",
                "{case}"
            );
            assert_eq!(
                get(&game, &format!("SYSTEMINFO.{case}.ret")),
                "null",
                "{case}"
            );
        }
        for name in COMMANDS.iter().filter(|n| **n != "FILEACT") {
            assert_eq!(get(&diff, &format!("{name}.identical")), "true", "{name}");
        }
        assert_eq!(get(&diff, "FILEACT.identical"), "false");
        for (i, (path, s, g)) in documented.into_iter().enumerate() {
            assert_eq!(
                get(&diff, &format!("leaves.{i}.path")),
                &format!("\"{path}\"")
            );
            assert_eq!(int(get(&diff, &format!("leaves.{i}.sdk"))), s);
            assert_eq!(int(get(&diff, &format!("leaves.{i}.game"))), g);
        }
        let check = rows(include_str!(
            "../../../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        for name in COMMANDS {
            let twin = get(&diff, &format!("twins.{}", name.to_lowercase()));
            assert!(
                check
                    .iter()
                    .any(|(k, v)| k.starts_with("handlers.") && k.ends_with(".game") && v == twin),
                "{name}: twin {twin} is a generator-verified game handler"
            );
        }
        assert_eq!(
            get(&diff, "twins.product"),
            get(&check, "game_extra_commands.99.game")
        );

        assert_eq!(get(&sdk, "FLASH.FILE+PLAY.ret"), "4294967295");
        assert_eq!(
            get(&sdk, "FLASH.FILE+PLAY.errors"),
            "[[\"0x45cb10\",104060]]"
        );
        assert_eq!(get(&sdk, "FLASH.FILE+PLAY.global_write_count"), "2");
        assert_eq!(get(&diff, "FLASH.identical"), "true");

        // the runtime facts the port models
        for name in ["S_INT", "S_FLT", "S_STR"] {
            let base = format!("{name}.0+0.");
            assert_eq!(get(&sdk, &format!("{base}ret")), "0", "{name} returns 0");
            assert_eq!(get(&sdk, &format!("{base}global_write_count")), "0");
            assert_eq!(get(&sdk, &format!("{base}external")), "null");
            assert_eq!(get(&sdk, &format!("{base}vars.0")), "-999");
        }
        for version in [495, 555] {
            let table = table_for(version);
            for name in ["S_INT", "S_FLT", "S_STR"] {
                let kind = table[COMMANDS.iter().position(|c| *c == name).unwrap()];
                assert!(
                    matches!(kind, HandlerKind::Noop),
                    "v{version}: {name} is the runtime no-op"
                );
            }
            for (i, name) in COMMANDS.iter().enumerate() {
                assert!(
                    !matches!(table[i], HandlerKind::Unknown | HandlerKind::ScriptError),
                    "v{version}: {name} has a handler"
                );
            }
        }
        assert_eq!(get(&sdk, "END.(none).global_write_count"), "1");
        assert_eq!(get(&sdk, "END.(none).global_writes.0.addr"), "\"0x7e05e8\"");
        assert_eq!(get(&sdk, "END.(none).global_writes.0.new"), "[1]");
        assert_eq!(get(&sdk, "END.RESTART.global_write_count"), "2");
        assert_eq!(
            get(&sdk, "END.RESTART.global_writes.0.addr"),
            "\"0x7e0284\""
        );
        assert_eq!(
            get(&sdk, "END.RESTART.global_writes.1.addr"),
            "\"0x7e05e8\""
        );
        assert_eq!(get(&sdk, "LABELINFO.#+LET+EXIST.vars.LET"), "1");
        assert_eq!(get(&sdk, "LABELINFO.#+LET.vars.LET"), "-999");
        assert_eq!(
            get(&sdk, "MOVIE.X+Y+SX+SY.global_write_count"),
            "4",
            "MOVIE[X,Y,SX,SY] stores the rectangle"
        );
        for (i, addr) in ["0x7e050c", "0x7e0510", "0x7e0514", "0x7e0518"]
            .into_iter()
            .enumerate()
        {
            assert_eq!(
                get(&sdk, &format!("MOVIE.X+Y+SX+SY.global_writes.{i}.addr")),
                &format!("\"{addr}\"")
            );
        }
        assert_eq!(
            get(&sdk, "FILEACT.FILE+FILE2+COPY.external.import"),
            "\"kernel32.dll!CopyFileA\""
        );
        assert_eq!(
            get(&sdk, "FILEACT.FILE+DELETE.external.import"),
            "\"kernel32.dll!DeleteFileA\""
        );
        assert_eq!(
            get(&sdk, "FILEACT.FILE+EXEC.external.import"),
            "\"shell32.dll!ShellExecuteExA\""
        );
        assert_eq!(
            get(&sdk, "CLIPACT.TEXT+SET.external.import"),
            "\"kernel32.dll!GlobalAlloc\""
        );
    }
}

#[cfg(test)]
mod system_screen_tests {
    use crate::test_evidence::{get, rows};

    #[test]
    fn system_screen_vectors_match_the_screen_contract() {
        let sdk = rows(include_str!(
            "../../../../../../reverse/evidence/p2_system_media_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../../../reverse/evidence/p2_system_media_vectors_game.flat.tsv"
        ));
        for (path, value) in &sdk {
            if path.starts_with("system_screen.") {
                assert_eq!(get(&game, path), value, "{path}");
            }
        }
        for key in [
            "screen_x_044c",
            "window_x_06ec",
            "client_x_0444",
            "backbuffer_x_0454",
        ] {
            assert_eq!(
                get(&sdk, &format!("system_screen.set_1280x720.{key}")),
                "1280"
            );
        }
        for key in [
            "screen_y_0450",
            "window_y_06ec",
            "client_y_0448",
            "backbuffer_y_0458",
        ] {
            assert_eq!(
                get(&sdk, &format!("system_screen.set_1280x720.{key}")),
                "720"
            );
        }
        assert_eq!(get(&sdk, "system_screen.set_1280x720.ret"), "0");
        assert_eq!(
            get(&sdk, "system_screen.nonpositive_ignored.screen_x_044c"),
            "1280"
        );
        assert_eq!(
            get(&sdk, "system_screen.nonpositive_ignored.screen_y_0450"),
            "720"
        );
    }
}
