use super::*;

impl Vm {
    pub(crate) fn op_load(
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
                        format!(
                            "LOAD MEM={slot} is invalid (memory slot numbers must be non-negative 32-bit integers)"
                        ),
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
                     packed); refusing to execute instead of guessing",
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
                 packed); refusing to execute instead of guessing",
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
}
