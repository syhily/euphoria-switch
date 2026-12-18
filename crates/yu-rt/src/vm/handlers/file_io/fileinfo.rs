use super::*;

impl Vm {
    pub(crate) fn op_fileinfo(
        &mut self,
        st: &mut ExecState,
        cmd: &Cmd,
    ) -> Result<StepOutcome, VmError> {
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
                self.report_unimplemented(
                    "FILEINFO",
                    "SIZE=1 missing FILE (file/fileinfo.html example 3)",
                );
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
}
