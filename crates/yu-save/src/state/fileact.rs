use super::*;
impl SaveState {
    pub fn apply_event(&mut self, ev: &VmEvent, yscm: &YscmTable) {
        let VmEvent::DomainCall {
            frame,
            domain: Domain::Save | Domain::File,
            name,
            ..
        } = ev
        else {
            return;
        };
        let args: Vec<(String, &Value)> = ev
            .domain_args(yscm)
            .map(|list| {
                list.into_iter()
                    .map(|a| (a.name.into_owned(), a.value))
                    .collect()
            })
            .unwrap_or_default();
        let command = name.as_str();
        match command {
            "SAVE" | "LOAD" | "SAVEEND" => {}
            "FILEACT" => {
                self.fileact_calls += 1;
                self.apply_fileact(*frame, &args);
            }
            "SAVEINFO" => {}
            "FILEINFO" => {}
            other => {
                self.push_diag(error::at_command(
                    error::unimplemented(
                        code::COMMAND_UNIMPLEMENTED,
                        format!("save/file domain command {other} is not wired"),
                    ),
                    *frame,
                    other,
                ));
            }
        }
    }

    pub fn apply_fileact(&mut self, frame: u64, args: &[(String, &Value)]) {
        let mut file: Option<String> = None;
        let mut file2: Option<String> = None;
        let mut folder: Option<String> = None;
        let mut copy = false;
        let mut delete = false;
        let mut exec = false;
        let mut layer_export = false;
        for (name, value) in args {
            let flag = |v: &Value| v.as_int().map(|n| n != 0).unwrap_or(false);
            match name.as_str() {
                "FILE" => {
                    if let Value::Str(bytes) = value {
                        file = Some(decode_name(bytes));
                    }
                }
                "FILE2" => {
                    if let Value::Str(bytes) = value {
                        file2 = Some(decode_name(bytes));
                    }
                }
                "FOLDER" => {
                    if let Value::Str(bytes) = value {
                        folder = Some(decode_name(bytes));
                    }
                }
                "COPY" => copy = flag(value),
                "DELETE" => delete = flag(value),
                "EXEC" => {
                    exec = flag(value);
                }
                "ID" | "BMP" | "PNG" | "JPG" => layer_export = layer_export || flag(value),
                "PARAM" | "SET" => {}
                _ => {}
            }
        }
        if layer_export {
            self.push_diag(error::at_command(
                error::unimplemented(
                    code::COMMAND_UNIMPLEMENTED,
                    "FILEACT layer export (ID/BMP/PNG/JPG) is not implemented (needs a gfx layer pixel export surface)"
                        .to_string(),
                ),
                frame,
                "FILEACT",
            ));
        }
        if exec {
            self.push_diag(error::at_command(
                error::info(
                    code::EXEC_REFUSED,
                    "FILEACT[EXEC] host security policy rejects external programs (official launches a subprocess; this kernel does not run EXEs)".to_string(),
                ),
                frame,
                "FILEACT",
            ));
        }
        if copy {
            self.fileact_copy(frame, file.as_deref(), file2.as_deref());
        }
        if delete {
            if let Some(folder) = folder.filter(|_| file.is_none()) {
                self.fileact_delete_dir(frame, &folder);
            } else {
                self.fileact_delete_file(frame, file.as_deref());
            }
        }
    }

    pub(crate) fn fileact_copy(&mut self, frame: u64, file: Option<&str>, file2: Option<&str>) {
        let (Some(from), Some(to)) = (file, file2) else {
            self.push_diag(error::at_command(
                error::recoverable(code::ARG_MISSING, "FILEACT[COPY] needs FILE and FILE2"),
                frame,
                "FILEACT",
            ));
            return;
        };
        if !self.writable {
            self.push_diag(error::at_command(
                error::recoverable(
                    code::WRITE_REFUSED,
                    format!("FILEACT[COPY {from} -> {to}] rejected: the save root is in read-only observation mode"),
                ),
                frame,
                "FILEACT",
            ));
            return;
        }
        let (src, dst) = match (self.confined_path(from), self.confined_path(to)) {
            (Ok(s), Ok(d)) => (s, d),
            (Err(d), _) | (_, Err(d)) => {
                self.push_diag(error::at_command(d, frame, "FILEACT"));
                return;
            }
        };
        match self.fs.copy(&src, &dst) {
            Ok(n) => {
                self.refresh_slots();
                self.push_diag(error::at_command(
                    error::info(
                        code::COMMAND_UNIMPLEMENTED,
                        format!("FILEACT[COPY] {from} -> {to}({n}B)"),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.push_diag(error::at_command(
                    error::recoverable(
                        code::FILE_MISSING,
                        format!("FILEACT[COPY] source does not exist: {from}"),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
            Err(e) => {
                self.push_diag(error::at_command(
                    error::recoverable(
                        code::FILE_WRITE,
                        format!("FILEACT[COPY] failed: {from} -> {to}: {e}"),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
        }
    }

    pub(crate) fn fileact_delete_file(&mut self, frame: u64, file: Option<&str>) {
        let Some(file) = file else {
            self.push_diag(error::at_command(
                error::recoverable(code::ARG_MISSING, "FILEACT[DELETE] missing FILE"),
                frame,
                "FILEACT",
            ));
            return;
        };
        if !self.writable {
            self.push_diag(error::at_command(
                error::recoverable(
                    code::WRITE_REFUSED,
                    format!("FILEACT[DELETE {file}] rejected: the save root is in read-only observation mode"),
                ),
                frame,
                "FILEACT",
            ));
            return;
        }
        let path = match self.confined_path(file) {
            Ok(path) => path,
            Err(diag) => {
                self.push_diag(error::at_command(diag, frame, "FILEACT"));
                return;
            }
        };
        match self.fs.remove_file(&path) {
            Ok(()) => {
                self.refresh_slots();
                self.push_diag(error::at_command(
                    error::info(
                        code::FILE_DELETED,
                        format!("FILEACT[DELETE] deleted {file}"),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.push_diag(error::at_command(
                    error::verbose(
                        code::FILE_MISSING,
                        format!("FILEACT[DELETE] target does not exist (idempotent): {file}"),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
            Err(e) => {
                self.push_diag(error::at_command(
                    error::recoverable(
                        code::FILE_WRITE,
                        format!("FILEACT[DELETE] failed: {file}: {e}"),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
        }
    }

    pub(crate) fn fileact_delete_dir(&mut self, frame: u64, folder: &str) {
        if !self.writable {
            self.push_diag(error::at_command(
                error::recoverable(
                    code::WRITE_REFUSED,
                    format!("FILEACT[DELETE FOLDER {folder}] rejected: the save root is in read-only observation mode"),
                ),
                frame,
                "FILEACT",
            ));
            return;
        }
        let path = match self.confined_path(folder) {
            Ok(path) => path,
            Err(diag) => {
                self.push_diag(error::at_command(diag, frame, "FILEACT"));
                return;
            }
        };

        match self.fs.remove_dir(&path) {
            Ok(()) => {
                self.push_diag(error::at_command(
                    error::info(
                        code::FILE_DELETED,
                        format!("FILEACT[DELETE] removed the empty folder {folder}"),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.push_diag(error::at_command(
                    error::recoverable(
                        code::FILE_MISSING,
                        format!("FILEACT[DELETE] folder does not exist: {folder}"),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
            Err(e) => {
                self.push_diag(error::at_command(
                    error::recoverable(
                        code::FILE_WRITE,
                        format!(
                            "FILEACT[DELETE] folder failed (empty folders only): {folder}: {e}"
                        ),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
        }
    }

    pub fn confined_path(&self, name: &str) -> Result<PathBuf, Diag> {
        if name.is_empty() {
            return Err(error::recoverable(code::ARG_MISSING, "path name is empty"));
        }
        let raw = Path::new(name);

        if has_absolute_root(raw) {
            for comp in raw.components() {
                if matches!(comp, std::path::Component::ParentDir) {
                    return Err(error::recoverable(
                        code::PATH_ESCAPE,
                        format!("path contains `..`: {name}"),
                    ));
                }
            }

            let visible_root = script_visible_root(&self.root);
            let (target, lexical_ok) =
                if raw == visible_root.as_path() || raw.starts_with(&visible_root) {
                    let rel = raw.strip_prefix(&visible_root).unwrap_or(Path::new(""));
                    let target = self.root.join(rel);
                    let ok = target == self.root || target.starts_with(&self.root);
                    (target, ok)
                } else {
                    let ok = raw == self.root.as_path() || raw.starts_with(&self.root);
                    (raw.to_path_buf(), ok)
                };

            let (Some(root), Some(resolved)) = (
                self.fs.canonicalize(&self.root),
                self.fs.canonicalize(&target),
            ) else {
                return if lexical_ok {
                    Ok(target)
                } else {
                    Err(error::recoverable(
                        code::PATH_ESCAPE,
                        format!("absolute path outside the save root: {name}"),
                    ))
                };
            };
            return if resolved.starts_with(&root) {
                Ok(resolved)
            } else {
                Err(error::recoverable(
                    code::PATH_ESCAPE,
                    format!("target escapes the save root after resolution: {name}"),
                ))
            };
        }

        let mut normalized = name.replace('\\', "/");

        while normalized.contains("//") {
            normalized = normalized.replace("//", "/");
        }
        let normalized = normalized.strip_prefix("./").unwrap_or(&normalized);
        let rel = normalized.strip_prefix("save/").unwrap_or(normalized);
        if rel.is_empty() {
            return Err(error::recoverable(code::ARG_MISSING, "path name is empty"));
        }
        if rel.split('/').any(|c| c == "..") {
            return Err(error::recoverable(
                code::PATH_ESCAPE,
                format!("path contains `..`: {name}"),
            ));
        }

        if rel.starts_with('/') || (cfg!(windows) && rel.contains(':')) {
            return Err(error::recoverable(
                code::PATH_ESCAPE,
                format!("path is absolute or drive-prefixed; rejected: {name}"),
            ));
        }
        let joined = self.root.join(rel);
        let Some(resolved) = self.fs.canonicalize(&joined) else {
            return Ok(joined);
        };
        let Some(root) = self.fs.canonicalize(&self.root) else {
            return Err(error::recoverable(
                code::PATH_ESCAPE,
                "save root does not exist (cannot check boundaries)",
            ));
        };
        if resolved.starts_with(&root) {
            Ok(resolved)
        } else {
            Err(error::recoverable(
                code::PATH_ESCAPE,
                format!("target escapes the save root after resolution: {name}"),
            ))
        }
    }
}
