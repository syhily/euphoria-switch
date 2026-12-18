use super::*;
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
            let name = names
                .get(usize::from(w.rec.kind))
                .map(String::as_str)
                .unwrap_or("");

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

    pub(crate) fn op_csvinfo(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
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
            let name = names
                .get(usize::from(w.rec.kind))
                .map(String::as_str)
                .unwrap_or("");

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

    pub(crate) fn cg_file_exists(&self, bytes: &[u8]) -> bool {
        let exists = |key: &[u8]| {
            yu_vfs::LookupKey::new(key, yu_vfs::Codec::Cp932)
                .ok()
                .is_some_and(|k| {
                    self.src.exists(&k) || self.aux.as_ref().is_some_and(|aux| aux.exists(&k))
                })
        };
        if exists(bytes) {
            return true;
        }

        if bytes.iter().rev().take(5).any(|b| *b == b'.') {
            return false;
        }
        let order: Vec<u8> = self
            .tables()
            .boot
            .config
            .image_ext_order
            .iter()
            .copied()
            .take_while(|c| *c != 0)
            .collect();
        let order = if order.is_empty() {
            vec![1, 2, 3, 4]
        } else {
            order
        };
        let v500 = self.tables().boot.yscm.version == 500;
        let mut exts: Vec<&'static str> = Vec::new();
        for code in order {
            let Some(ext) = yu_format::image_ext::extension(code, v500) else {
                continue;
            };

            exts.push(ext.trim_start_matches('.'));
        }

        if !exts.contains(&"webp") {
            exts.push("webp");
        }
        for ext in exts {
            let mut key = bytes.to_vec();
            key.push(b'.');
            key.extend_from_slice(ext.as_bytes());
            if exists(&key) {
                return true;
            }
        }
        false
    }

    pub(crate) fn resolve_file_path(&self, path: &[u8]) -> Option<std::path::PathBuf> {
        self.save_root_path(path)
    }

    pub(crate) fn disk_dir_exists(&self, path: &[u8]) -> bool {
        let decoded = yu_format::Codec::Cp932
            .decode(path, path)
            .unwrap_or_else(|_| String::from_utf8_lossy(path).into_owned());
        let text = decoded.replace('\\', "/");
        if text.is_empty() || text.split('/').any(|c| c == "..") {
            return false;
        }
        let candidate = std::path::Path::new(&text);
        if candidate.is_absolute() {
            return candidate.is_dir();
        }

        let root = match self.system_root.as_deref() {
            Some(root) => root.to_path_buf(),
            None => {
                let Some(prefix) = self.paths.system_path.as_deref() else {
                    return false;
                };
                let Ok(decoded) = self.script_codec.decode(prefix, prefix) else {
                    return false;
                };
                std::path::PathBuf::from(decoded)
            }
        };
        root.join(text.trim_start_matches('/')).is_dir()
    }

    pub(crate) fn file_association(&self, _path: &std::path::Path) -> Option<Vec<u8>> {
        Some(Vec::new())
    }

    pub(crate) fn var_snapshot(&self, var: VarRef) -> Option<crate::event::VarSnapshot> {
        let slot = self.store.slot(var)?;
        Some(crate::event::VarSnapshot {
            ty: slot.ty,
            dims: slot.dims.iter().map(|&d| d as u32).collect(),
            data: slot.to_values(),
        })
    }

    pub(crate) fn var_snapshot_at(
        &self,
        var: VarRef,
        indices: &[i64],
        value: &Value,
    ) -> Option<crate::event::VarSnapshot> {
        if indices.is_empty() {
            return self.var_snapshot(var);
        }
        let slot = self.store.slot(var)?;
        if indices.len() != slot.dims.len() {
            return None;
        }
        Some(crate::event::VarSnapshot {
            ty: slot.ty,
            dims: Vec::new(),
            data: vec![value.clone()],
        })
    }

    pub(crate) fn globals_of_group(
        &self,
        ty: ElemType,
        group: u8,
    ) -> Vec<(u16, crate::event::VarSnapshot)> {
        self.globals_restore
            .iter()
            .filter(|g| g.group == group && g.ty == ty)
            .filter_map(|g| {
                let var = g.var;
                self.var_snapshot(var).map(|snap| (var.id, snap))
            })
            .collect()
    }

    pub(crate) fn restore_snapshot(
        &mut self,
        var: VarRef,
        indices: &[i64],
        snap: &crate::event::VarSnapshot,
    ) -> Result<(), yu_diag::Diag> {
        let Some((ty, dims)) = self.var_shape(var) else {
            return Err(diag::recoverable(
                code::rt::VAR_UNDECLARED,
                Boundary::Script,
                format!(
                    "LOAD target not declared: {} (manual: the script must declare the same-typed variable before loading)",
                    var.display()
                ),
            ));
        };
        if !indices.is_empty() {
            if indices.len() != dims.len() {
                return Err(diag::recoverable(
                    code::rt::VAR_SHAPE,
                    Boundary::Script,
                    format!(
                        "LOAD target {} got {} indices for a {}-dimensional variable (partial-index restore is not evidenced)",
                        var.display(),
                        indices.len(),
                        dims.len()
                    ),
                ));
            }
            if ty != snap.ty || !snap.dims.is_empty() || snap.data.len() != 1 {
                return Err(diag::recoverable(
                    code::rt::VAR_SHAPE,
                    Boundary::Script,
                    format!(
                        "LOAD element block type/shape mismatch: target {} = {} (indices {indices:?}),\
                         block = {}{:?}[{} elements] (manual load.html)",
                        var.display(),
                        ty.as_str(),
                        snap.ty.as_str(),
                        snap.dims,
                        snap.data.len()
                    ),
                ));
            }
            return self.store.write(var, indices, &snap.data[0]);
        }
        let dims_match = dims.len() == snap.dims.len()
            && dims.iter().zip(&snap.dims).all(|(&a, &b)| a as u32 == b);
        if ty != snap.ty || !dims_match {
            return Err(diag::recoverable(
                code::rt::VAR_SHAPE,
                Boundary::Script,
                format!(
                    "LOAD type/dimension mismatch: target {} = {}{:?}, block = {}{:?} (manual load.html)",
                    var.display(),
                    ty.as_str(),
                    dims,
                    snap.ty.as_str(),
                    snap.dims
                ),
            ));
        }
        self.store.restore_elements(var, snap.data.clone())
    }

    pub(crate) fn op_saveend(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
        let args = self.eval_arg_windows(st, cmd);
        self.emit_domain(Domain::Save, "SAVEEND", args);
        if let Some(host) = self.save_host.as_mut() {
            host.save_end();
        }
        Ok(StepOutcome::Continue)
    }

    pub(crate) fn compose_layer_id(id: &[u8], idno: Option<i64>) -> Vec<u8> {
        match idno {
            Some(n) => {
                let mut out = Vec::with_capacity(id.len() + 1 + 20);
                out.extend_from_slice(id);
                out.push(b'.');
                out.extend_from_slice(n.to_string().as_bytes());
                out
            }
            None => id.to_vec(),
        }
    }

    pub(crate) fn group_of_name(name: &str) -> (ElemType, u8) {
        let (ty, rest) = if let Some(rest) = name.strip_prefix("G_INT") {
            (ElemType::Int, rest)
        } else if let Some(rest) = name.strip_prefix("G_FLT") {
            (ElemType::Float, rest)
        } else {
            (ElemType::Str, name.strip_prefix("G_STR").unwrap_or(""))
        };
        (ty, rest.parse::<u8>().unwrap_or(1))
    }

    pub(crate) fn ensure_sd_ext(name: &str) -> String {
        if name.ends_with(".sd") {
            name.to_string()
        } else {
            format!("{name}.sd")
        }
    }
}
