use super::helpers::*;
use super::*;

impl Vm {

   
   
   
   
   
   
   
   
   
   
   
   
   
   
   
   
   
   
   
    pub(super) fn op_csv(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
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

   
   
   
   
   
   
    pub(super) fn write_csv_cells(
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
   
   
   
   
   
   
   
   
   
   
   
   
   
   
   
   
   
   
   
    pub(super) fn op_csvinfo(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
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
                format!("CSVINFO missing the FILE argument ({})", if data { "DATA" } else { "SIZE" }),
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

   
   
   
   
   
   
   
   
   
   
   
   
   
   
    pub(super) fn op_fileinfo(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
       
       
        let names: &[String] = &cmd.param_names;
        let mut file: Option<Vec<u8>> = None;
        let mut folder: Option<Vec<u8>> = None;
       
       
       
        let mut cgfile: Option<Vec<u8>> = None;
        let mut exist = false;
        let mut size = false;
        let mut relation = false;
        let mut target: Option<crate::expr::LValue> = None;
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
                "LET" => {
                    let lv = self.eval_lvalue_window(st, w)?;
                    let var = self.canonical_var(lv.var);
                   
                   
                    if let Ok(v) = self.read_var(st, var, &lv.indices) {
                        args.push(ArgValue::with_ref(w.rec.kind, v, var));
                    }
                    target = Some(lv);
                }
                "CGFILE" => {
                    if let Ok(v) = self.eval_window(st, w) {
                        if let Value::Str(bytes) = &v {
                            cgfile = Some(bytes.clone());
                        }
                        args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                "FILE" | "FOLDER" => {
                    if let Ok(v) = self.eval_window(st, w) {
                        if let Value::Str(bytes) = &v {
                            if name == "FILE" {
                                file = Some(bytes.clone());
                            } else {
                                folder = Some(bytes.clone());
                            }
                        }
                        args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                "EXIST" => {
                    if let Ok(v) = self.eval_window(st, w) {
                        exist = v.as_f64().map(|n| n != 0.0).unwrap_or(false);
                        args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                "SIZE" => {
                    if let Ok(v) = self.eval_window(st, w) {
                        size = v.as_f64().map(|n| n != 0.0).unwrap_or(false);
                        args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                "RELATION" => {
                    if let Ok(v) = self.eval_window(st, w) {
                        relation = v.as_f64().map(|n| n != 0.0).unwrap_or(false);
                        args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
                _ => {
                    if let Ok(v) = self.eval_window(st, w) {
                        args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
            }
        }
       
        self.emit_domain(Domain::File, "FILEINFO", args);
       
       
       
       
       
       
       
       
       
       
        if exist && target.is_some() {
            if let Some(bytes) = cgfile {
                let present = self.cg_file_exists(&bytes);
                self.report(diag::verbose(
                    code::rt::FILEINFO_TRACE,
                    Boundary::Script,
                    format!(
                        "FILEINFO[CGFILE] {:?} -> {}",
                        String::from_utf8_lossy(&bytes),
                        i32::from(present)
                    ),
                ));
                if let Some(target) = target {
                    self.write_target(st, &target, &Value::Int(i64::from(present)))?;
                }
                return Ok(StepOutcome::Continue);
            }
        }
       
       
       
       
       
       
       
        if let Some(folder) = folder {
            let Some(target) = target else {
                return Ok(StepOutcome::Continue);
            };
            if exist {
                let present = self.disk_dir_exists(&folder);
                self.write_target(st, &target, &Value::Int(i64::from(present)))?;
                return Ok(StepOutcome::Continue);
            }
            if size {
                self.write_target(st, &target, &Value::Int(0))?;
                return Ok(StepOutcome::Continue);
            }
            if relation {
                let ty = self
                    .var_shape(target.var)
                    .map(|(t, _)| t)
                    .unwrap_or(ElemType::Int);

                let v = match ty {
                    ElemType::Int => Value::Int(0),
                    ElemType::Float => Value::Float(0.0),
                    ElemType::Str => Value::Str(Vec::new()),
                };
                self.write_target(st, &target, &v)?;
            }
            return Ok(StepOutcome::Continue);
        }
       
       
       
       
        if relation {
            let Some(bytes) = file.clone() else {
                self.report_unimplemented(
                    "FILEINFO",
                    "RELATION=1 missing FILE (file/fileinfo.html example 4)",
                );
                return Ok(StepOutcome::Continue);
            };
            if let Some(target) = target.clone() {
                let resolved = self.resolve_file_path(&bytes);
                let assoc = resolved
                    .and_then(|path| self.file_association(&path))
                    .unwrap_or_default();
                self.write_target(st, &target, &Value::Str(assoc))?;
            }
            return Ok(StepOutcome::Continue);
        }
       
       
       
        if size {
            let Some(bytes) = file.clone() else {
                self.report_unimplemented("FILEINFO", "SIZE=1 missing FILE (file/fileinfo.html example 3)");
                return Ok(StepOutcome::Continue);
            };
            let len = self
                .resolve_file_path(&bytes)
                .and_then(|path| std::fs::metadata(&path).ok())
                .filter(|m| m.is_file())
                .map(|m| m.len())
                .unwrap_or(0);
            if let Some(target) = target {
                self.write_target(st, &target, &Value::Int(len as i64))?;
            }
            return Ok(StepOutcome::Continue);
        }
       
       
        if !exist || target.is_none() {
            return Ok(StepOutcome::Continue);
        }
        let Some(bytes) = file else {
           
            return Ok(StepOutcome::Continue);
        };
        let mut present = match yu_vfs::LookupKey::new(&bytes, yu_vfs::Codec::Cp932) {
            Ok(key) => {
                self.src.exists(&key) || self.aux.as_ref().is_some_and(|aux| aux.exists(&key))
            }
            Err(diag) => {
                self.report(diag);
                false
            }
        };
       
       
       
       
       
        if !present {
            present = self.save_root_fs_exists(&bytes);
        }
        if let Some(target) = target {
            let value = Value::Int(if present { 1 } else { 0 });
            self.write_target(st, &target, &value)?;
        }
        Ok(StepOutcome::Continue)
    }

   
   
   
   
   
   
   
   
   
   
   
    fn cg_file_exists(&self, bytes: &[u8]) -> bool {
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

   
   
   
   
   
   
   
   
   
    fn save_root_path(&self, path: &[u8]) -> Option<std::path::PathBuf> {
       
       
       
       
       
       
       
       
       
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
                } else if !path.is_empty()
                    && !path.contains(&b'/')
                    && !path.contains(&b'\\')
                {
                   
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

   
   
   
    pub(super) fn save_root_fs_exists(&self, path: &[u8]) -> bool {
        self.save_root_path(path).is_some_and(|p| p.exists())
    }

   
   
   
   
   
    pub(super) fn resolve_file_path(&self, path: &[u8]) -> Option<std::path::PathBuf> {
        self.save_root_path(path)
    }

   
   
   
   
   
   
    pub(super) fn disk_dir_exists(&self, path: &[u8]) -> bool {
       
       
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

   
   
   
   
   
   
   
    pub(super) fn file_association(&self, _path: &std::path::Path) -> Option<Vec<u8>> {
        Some(Vec::new())
    }

   

   
   
   
   
   
    pub(super) fn var_snapshot(&self, var: VarRef) -> Option<crate::event::VarSnapshot> {
        let slot = self.store.slot(var)?;
        Some(crate::event::VarSnapshot {
            ty: slot.ty,
            dims: slot.dims.iter().map(|&d| d as u32).collect(),
            data: slot.data.clone(),
        })
    }

   
   
   
   
   
   
   
   
   
    pub(super) fn var_snapshot_at(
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

   
   
    pub(super) fn globals_of_group(&self, ty: ElemType, group: u8) -> Vec<(u16, crate::event::VarSnapshot)> {
        self.globals_restore
            .iter()
            .filter(|g| g.group == group && g.ty == ty)
            .filter_map(|g| {
                let var = g.var;
                self.var_snapshot(var).map(|snap| (var.id, snap))
            })
            .collect()
    }

   
   
   
   
   
   
   
   
   
   
   
   
   
   
   
   
   
   
   
   
    pub(super) fn op_save(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
       
       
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
                            format!("SAVE[SET] target not declared: {} (block content is not guessed)", var.display()),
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
                    format!("SAVE[FILE] name with .sd exceeds 32 bytes (manual file/save.html): {file}"),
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

   
   
   
   
   
   
   
    pub(super) fn op_load(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
       
       
        let names: &[String] = &cmd.param_names;
       
       
       
        let idno_name = if names.iter().any(|n| n == "IDNO") {
            "IDNO"
        } else {
            "NO"
        };
        let mut file: Option<String> = None;
       
       
        let mut mem: Option<i64> = None;
        let mut dno: Option<i64> = None;
        let mut target: Option<LValue> = None;
        let mut layer_id = false;
        let mut layer_id_bytes: Option<Vec<u8>> = None;
        let mut layer_idno: Option<i64> = None;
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
                "LET" => {
                    let lv = self.eval_lvalue_window(st, w)?;
                    let var = self.canonical_var(lv.var);
                    if let Ok(v) = self.read_var(st, var, &lv.indices) {
                        args.push(ArgValue::with_ref(w.rec.kind, v, var));
                    }
                    target = Some(lv);
                }
                "FILE" => {
                    if let Ok(v) = self.eval_window(st, w) {
                        if let Value::Str(bytes) = &v {
                            file = Some(
                                yu_format::Codec::Cp932
                                    .decode(bytes, b"load-file")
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
                _ => {
                    if let Ok(v) = self.eval_window(st, w) {
                        args.push(ArgValue::new(w.rec.kind, v));
                    }
                }
            }
        }
        self.emit_domain(Domain::Save, "LOAD", args);
        if mem.is_some() && file.is_some() {
            self.report(diag::verbose(
                code::rt::MEM_TRACE,
                Boundary::Script,
                "LOAD given both FILE and MEM: MEM wins (official 0x4447c8); FILE is ignored",
            ));
        }
        if layer_id {
           
           
           
            let composed = layer_id_bytes
                .as_deref()
                .map(|id| Self::compose_layer_id(id, layer_idno));
           
            if mem.is_none() && (file.is_none() || dno.is_none() || composed.is_none()) {
                self.report(diag::recoverable(
                    code::rt::CMD_SLOT,
                    Boundary::Script,
                    "LOAD[ID] missing FILE/DNO/ID",
                ));
                return Ok(StepOutcome::Continue);
            }
            let (Some(dno), Some(id)) = (dno, composed.as_deref()) else {
                self.report(diag::recoverable(
                    code::rt::CMD_SLOT,
                    Boundary::Script,
                    "LOAD[ID] missing DNO/ID",
                ));
                return Ok(StepOutcome::Continue);
            };
           
           
           
            let dno_min = if mem.is_some() { 0 } else { 1 };
            let dno_max = i64::from(self.save_host.as_ref().map_or(1024, |h| h.dno_limit()));
            if !(dno_min..=dno_max).contains(&dno) {
                self.report(diag::recoverable(
                    code::rt::CMD_SLOT,
                    Boundary::Script,
                    format!("LOAD DNO={dno} out of range ({dno_min}..={dno_max})"),
                ));
                return Ok(StepOutcome::Continue);
            }
           
            let mem_slot = match mem {
                Some(slot) if (0..=i64::from(u32::MAX)).contains(&slot) => Some(slot as u32),
                Some(slot) => {
                    self.report(diag::recoverable(
                        code::rt::CMD_SLOT,
                        Boundary::Script,
                        format!("LOAD MEM={slot} is invalid (memory slot numbers must be non-negative 32-bit integers)"),
                    ));
                    return Ok(StepOutcome::Continue);
                }
                None => None,
            };
            if mem_slot == Some(99_999) {
               
               
               
                self.report(diag::recoverable(
                    code::rt::CMD_SLOT,
                    Boundary::Script,
                    "LOAD[MEM=99999]: official LOAD has no 99999 branch (only SAVE has 0..499 \
                     打包);拒绝执行,不猜",
                ));
                return Ok(StepOutcome::Continue);
            }
            let loaded = match self.save_host.as_mut() {
                Some(host) => match mem_slot {
                    Some(slot) => host.load_image_mem(slot, dno as u32),
                    None => match file.as_deref() {
                        Some(file) => host.load_image(&Self::ensure_sd_ext(file), dno as u32),
                        None => {
                            self.report(diag::recoverable(
                                code::rt::CMD_SLOT,
                                Boundary::Script,
                                "LOAD[ID] missing FILE/MEM",
                            ));
                            return Ok(StepOutcome::Continue);
                        }
                    },
                },
                None => return Ok(StepOutcome::Continue),
            };
            match loaded {
                Ok(image) => {
                    let applied = match self.graphics_host.as_mut() {
                        Some(host) => host.restore_layer(id, &image),
                        None => Ok(false),
                    };
                    match applied {
                        Ok(true) => {}
                        Ok(false) => self.report_unimplemented(
                            "LOAD",
                            "LOAD[ID] layer restore: the graphics host did not accept layer pixels (H-P4-02)",
                        ),
                        Err(d) => self.report(d),
                    }
                }
                Err(d) => self.report(d),
            }
            return Ok(StepOutcome::Continue);
        }
       
        if mem.is_none() && file.is_none() {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "LOAD missing FILE",
            ));
            return Ok(StepOutcome::Continue);
        }
        let Some(dno) = dno else {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "LOAD missing DNO",
            ));
            return Ok(StepOutcome::Continue);
        };
       
       
        let dno_min = if mem.is_some() { 0 } else { 1 };
        let dno_max = i64::from(self.save_host.as_ref().map_or(1024, |h| h.dno_limit()));
        if !(dno_min..=dno_max).contains(&dno) {
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                format!("LOAD DNO={dno} out of range ({dno_min}..={dno_max})"),
            ));
            return Ok(StepOutcome::Continue);
        }
       
        let mem_slot = match mem {
            Some(slot) if (0..=i64::from(u32::MAX)).contains(&slot) => Some(slot as u32),
            Some(slot) => {
                self.report(diag::recoverable(
                    code::rt::CMD_SLOT,
                    Boundary::Script,
                    format!("LOAD MEM={slot} is invalid (memory slot numbers must be non-negative 32-bit integers)"),
                ));
                return Ok(StepOutcome::Continue);
            }
            None => None,
        };
        if mem_slot == Some(99_999) {
           
            self.report(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                "LOAD[MEM=99999]: official LOAD has no 99999 branch (only SAVE has 0..499 \
                 打包);拒绝执行,不猜",
            ));
            return Ok(StepOutcome::Continue);
        }
       
       
       
        if self.semantics().save_mem_pack && mem_slot.is_none() && dno == 1024 {
            let Some(file) = file.as_deref() else {
                self.report(diag::recoverable(
                    code::rt::CMD_SLOT,
                    Boundary::Script,
                    "LOAD[FILE DNO=1024] missing FILE",
                ));
                return Ok(StepOutcome::Continue);
            };
            let result = match self.save_host.as_mut() {
                Some(host) => host.load_mem_pack(&Self::ensure_sd_ext(file)),
                None => Ok(()),
            };
            if let Err(d) = result {
                self.report(d);
            }
            return Ok(StepOutcome::Continue);
        }
        let (dno, target) = (dno as u32, target);
       
        let loaded = match self.save_host.as_mut() {
            Some(host) => match mem_slot {
                Some(slot) => host.load_block_mem(slot, dno),
                None => {
                    let Some(file) = file else {
                        self.report(diag::recoverable(
                            code::rt::CMD_SLOT,
                            Boundary::Script,
                            "LOAD missing FILE/MEM (no save source)",
                        ));
                        return Ok(StepOutcome::Continue);
                    };
                    host.load_block(&Self::ensure_sd_ext(&file), dno)
                }
            },
            None => return Ok(StepOutcome::Continue),
        };
        let block = match loaded {
            Ok(block) => block,
            Err(d) => {
               
               
                self.report(d);
                return Ok(StepOutcome::Continue);
            }
        };
        for item in block.vars {
           
           
           
            let (var, indices) = match item.var {
                Some(var) => (self.canonical_var(var), Vec::new()),
                None => match &target {
                    Some(lv) => (self.canonical_var(lv.var), lv.indices.to_vec()),
                    None => continue,

                },
            };
            if let Err(d) = self.restore_snapshot(var, &indices, &item.snap) {
                self.report(d);
            }
        }
        Ok(StepOutcome::Continue)
    }

   
   
   
   
    pub(super) fn restore_snapshot(
        &mut self,
        var: VarRef,
        indices: &[i64],
        snap: &crate::event::VarSnapshot,
    ) -> Result<(), yu_log::Diag> {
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
                         块 = {}{:?}[{} 个元素](手册 load.html)",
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

   
    pub(super) fn op_saveend(&mut self, st: &mut ExecState, cmd: &Cmd) -> Result<StepOutcome, VmError> {
        let args = self.eval_arg_windows(st, cmd);
        self.emit_domain(Domain::Save, "SAVEEND", args);
        if let Some(host) = self.save_host.as_mut() {
            host.save_end();
        }
        Ok(StepOutcome::Continue)
    }

   
   
   
   
   
   
   
    pub(super) fn compose_layer_id(id: &[u8], idno: Option<i64>) -> Vec<u8> {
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

   
   
    pub(super) fn group_of_name(name: &str) -> (ElemType, u8) {
        let (ty, rest) = if let Some(rest) = name.strip_prefix("G_INT") {
            (ElemType::Int, rest)
        } else if let Some(rest) = name.strip_prefix("G_FLT") {
            (ElemType::Float, rest)
        } else {
            (ElemType::Str, name.strip_prefix("G_STR").unwrap_or(""))
        };
        (ty, rest.parse::<u8>().unwrap_or(1))
    }

   
   
    pub(super) fn ensure_sd_ext(name: &str) -> String {
        if name.ends_with(".sd") {
            name.to_string()
        } else {
            format!("{name}.sd")
        }
    }
}
