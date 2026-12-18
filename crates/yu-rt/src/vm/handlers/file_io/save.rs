use super::*;
impl Vm {
    pub(crate) fn save_root_path(&self, path: &[u8]) -> Option<std::path::PathBuf> {
        let prefixed = self
            .paths
            .save_path
            .as_deref()
            .is_some_and(|prefix| path.starts_with(prefix));

        let save_prefixed = path.starts_with(b"save/") || path.starts_with(b"save\\");
        let rel: &[u8] = match self.paths.save_path.as_deref() {
            Some(prefix) if path.starts_with(prefix) => &path[prefix.len()..],
            _ => {
                if let Some(rest) = path
                    .strip_prefix(b"save/")
                    .or_else(|| path.strip_prefix(b"save\\"))
                {
                    rest
                } else if !path.is_empty() && !path.contains(&b'/') && !path.contains(&b'\\') {
                    path
                } else {
                    return None;
                }
            }
        };
        if rel.is_empty() {
            return None;
        }
        let text = self.script_codec.decode(rel, rel).ok()?;

        let mut text = text.replace('\\', "/");
        while text.contains("//") {
            text = text.replace("//", "/");
        }
        if prefixed || save_prefixed {
            text = text.trim_start_matches('/').to_string();
        }
        if text.split('/').any(|c| c == "..") {
            return None;
        }

        if text.starts_with('/') || (cfg!(windows) && text.contains(':')) {
            return None;
        }
        let root = match self.save_root.as_deref() {
            Some(root) => root.to_path_buf(),
            None => {
                let prefix = self.paths.save_path.as_deref()?;
                std::path::PathBuf::from(self.script_codec.decode(prefix, prefix).ok()?)
            }
        };
        Some(root.join(text))
    }

    pub(crate) fn save_root_fs_exists(&self, path: &[u8]) -> bool {
        self.save_root_path(path).is_some_and(|p| p.exists())
    }

    pub(crate) fn op_save(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let names: &[String] = &cmd.param_names;

        let idno_name = if names.iter().any(|n| n == "IDNO") {
            "IDNO"
        } else {
            "NO"
        };
        let mut file: Option<String> = None;

        let mut mem: Option<i64> = None;
        let mut dno: Option<i64> = None;
        let mut set: Option<(LValue, Value)> = None;
        let mut layer_id = false;

        let mut layer_id_bytes: Option<Vec<u8>> = None;
        let mut layer_idno: Option<i64> = None;

        let mut group_slot: Option<(ElemType, u8)> = None;
        let mut args: Vec<ArgValue> = Vec::new();
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let name = names
                .get(usize::from(w.rec.kind))
                .map(String::as_str)
                .unwrap_or("");
            match name {
                "SET" => {
                    let lv = self.eval_lvalue_window(st, w)?;
                    let var = self.canonical_var(lv.var);
                    let v = self.read_var(st, var, &lv.indices)?;
                    args.push(ArgValue::with_ref(w.rec.kind, v.clone(), var));
                    set = Some((lv, v));
                }
                "FILE" => {
                    if let Ok(v) = self.eval_window(st, w) {
                        if let Value::Str(bytes) = &v {
                            file = Some(
                                yu_format::Codec::Cp932
                                    .decode(bytes, b"save-file")
                                    .unwrap_or_else(|_| {
                                        String::from_utf8_lossy(bytes).into_owned()
                                    }),
                            );
                        }
                        args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                "MEM" => {
                    if let Ok(v) = self.eval_window(st, w) {
                        mem = v.as_int();
                        args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                "DNO" => {
                    if let Ok(v) = self.eval_window(st, w) {
                        dno = v.as_int();
                        args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                "ID" => {
                    layer_id = true;
                    if let Ok(v) = self.eval_window(st, w) {
                        if let Value::Str(bytes) = &v {
                            layer_id_bytes = Some(bytes.clone());
                        }
                        args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                n if n == idno_name => {
                    if let Ok(v) = self.eval_window(st, w) {
                        layer_idno = v.as_int();
                        args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                "G_INT" | "G_INT2" | "G_INT3" | "G_INT4" | "G_FLT" | "G_FLT2" | "G_FLT3"
                | "G_FLT4" | "G_STR" | "G_STR2" | "G_STR3" | "G_STR4" => {
                    if group_slot.is_none() {
                        if let Ok(v) = self.eval_window(st, w) {
                            group_slot = Some(Self::group_of_name(name));
                            args.push(ArgValue::new(w.rec.kind, v));
                        }
                    }
                }
                _ => {
                    if let Ok(v) = self.eval_window(st, w) {
                        args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
            }
        }
        self.emit_domain(Domain::Save, "SAVE", args);

        if mem == Some(99_999) {
            let failure = match self.save_host.as_mut() {
                Some(host) => host.pack_mem().err(),
                None => None,
            };
            if let Some(d) = failure {
                return Err(VmError::from(self.locate(d)));
            }
            return Ok(StepOutcome::Continue);
        }

        if let Some(dno) = dno {
            let dno_min = if mem.is_some() { 0 } else { 1 };
            let dno_max = i64::from(self.save_host.as_ref().map_or(1024, |h| h.dno_limit()));
            if !(dno_min..=dno_max).contains(&dno) {
                self.report(diag::recoverable(
                    code::rt::CMD_SLOT,
                    Boundary::Script,
                    format!("SAVE DNO={dno} out of range ({dno_min}..={dno_max})"),
                ));
                return Ok(StepOutcome::Continue);
            }
            let dno = dno as u32;

            if layer_id {
                let composed = layer_id_bytes
                    .as_deref()
                    .map(|id| Self::compose_layer_id(id, layer_idno));
                let captured = match (self.graphics_host.as_mut(), composed.as_deref()) {
                    (Some(host), Some(id)) => match host.capture_layer(id) {
                        Ok(img) => img,
                        Err(d) => {
                            self.report(d);
                            None
                        }
                    },
                    _ => None,
                };
                match captured {
                    Some(image) => {
                        let failure = match self.save_host.as_mut() {
                            Some(host) => host.reserve_image(dno, &image).err(),
                            None => None,
                        };
                        if let Some(d) = failure {
                            return Err(VmError::from(self.locate(d)));
                        }
                    }
                    None => self.report_unimplemented(
                        "SAVE",
                        "SAVE[ID] layer snapshot: the graphics host provided no layer pixels (H-P4-02)",
                    ),
                }
            } else if let Some((ty, group)) = group_slot {
                let vars = self.globals_of_group(ty, group);
                let failure = match self.save_host.as_mut() {
                    Some(host) => host.reserve_group(dno, ty, group, &vars).err(),
                    None => None,
                };
                if let Some(d) = failure {
                    return Err(VmError::from(self.locate(d)));
                }
            } else if let Some((lv, v)) = set {
                let var = self.canonical_var(lv.var);

                let snap = self.var_snapshot_at(var, &lv.indices, &v).or_else(|| {
                    (var.id < self.sys_count).then(|| {
                        let ty = match &v {
                            Value::Int(_) => ElemType::Int,
                            Value::Float(_) => ElemType::Float,
                            Value::Str(_) => ElemType::Str,
                        };
                        crate::event::VarSnapshot {
                            ty,
                            dims: Vec::new(),
                            data: vec![v],
                        }
                    })
                });
                match snap {
                    Some(snap) => {
                        let failure = match self.save_host.as_mut() {
                            Some(host) => host.reserve(dno, var, &snap).err(),
                            None => None,
                        };
                        if let Some(d) = failure {
                            return Err(VmError::from(self.locate(d)));
                        }
                    }
                    None => {
                        self.report(diag::recoverable(
                            code::rt::VAR_UNDECLARED,
                            Boundary::Script,
                            format!(
                                "SAVE[SET] target not declared: {} (block content is not guessed)",
                                var.display()
                            ),
                        ));
                    }
                }
            } else if !layer_id {
                self.report(diag::recoverable(
                    code::rt::CMD_SLOT,
                    Boundary::Script,
                    "SAVE missing SET/G_* (nothing to reserve)",
                ));
            }
        }

        if mem.is_some() && file.is_some() {
            self.report(diag::verbose(
                code::rt::MEM_TRACE,
                Boundary::Script,
                "SAVE given both FILE and MEM: MEM wins (official 0x44b874); FILE is ignored",
            ));
        }
        if let Some(slot) = mem {
            if !(0..=i64::from(u32::MAX)).contains(&slot) {
                self.report(diag::recoverable(
                    code::rt::CMD_SLOT,
                    Boundary::Script,
                    format!("SAVE MEM={slot} is invalid (memory slot numbers must be non-negative 32-bit integers)"),
                ));
                return Ok(StepOutcome::Continue);
            }
            let slot = slot as u32;
            let failure = match self.save_host.as_mut() {
                Some(host) => host.save_mem(slot).err(),
                None => None,
            };
            if let Some(d) = failure {
                return Err(VmError::from(self.locate(d)));
            }
            return Ok(StepOutcome::Continue);
        }

        if let Some(file) = file {
            let name = Self::ensure_sd_ext(&file);
            if name.len() > 32 {
                self.report(diag::recoverable(
                    code::rt::CMD_SLOT,
                    Boundary::Script,
                    format!(
                        "SAVE[FILE] name with .sd exceeds 32 bytes (manual file/save.html): {file}"
                    ),
                ));
                return Ok(StepOutcome::Continue);
            }
            let failure = match self.save_host.as_mut() {
                Some(host) => host.flush(&name).err(),
                None => None,
            };
            if let Some(d) = failure {
                return Err(VmError::from(self.locate(d)));
            }
        }
        Ok(StepOutcome::Continue)
    }
}
