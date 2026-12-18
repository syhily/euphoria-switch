use super::*;
impl Vm {
    #[must_use]
    pub fn task_positions(&self) -> Vec<(String, u32, u32)> {
        let mut out: Vec<(String, u32, u32)> = self
            .exec
            .iter()
            .map(|(name, state)| (name.clone(), state.script_id, state.pc))
            .collect();
        if let Some((name, state)) = &self.exec_slot {
            out.push((name.clone(), state.script_id, state.pc));
        }
        out.sort();
        out
    }

    pub(crate) fn list_asset_dir(&self, prefix: &[u8]) -> Vec<Vec<u8>> {
        let Ok(key) = yu_vfs::LookupKey::new(prefix, yu_vfs::Codec::Cp932) else {
            return Vec::new();
        };
        let entries = match self.src.list(&key) {
            Ok(entries) => entries,
            Err(_) => match self.aux.as_ref().map(|aux| aux.list(&key)) {
                Some(Ok(entries)) => entries,
                _ => return Vec::new(),
            },
        };
        entries
            .into_iter()
            .filter(|e| !matches!(e.kind, yu_vfs::EntryKind::Dir))
            .map(|e| e.name)
            .take(0x2000)
            .collect()
    }

    pub fn answer_dialog(
        &mut self,
        id: u64,
        button: u8,
        text: Option<&[u8]>,
    ) -> Result<(), yu_diag::Diag> {
        let Some(pos) = self.dialogs.iter().position(|d| d.id == id) else {
            return Err(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                format!("DIALOG#{id} does not exist or is already answered"),
            ));
        };
        let request = &self.dialogs[pos];
        if !request.accepts_button(button) {
            return Err(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                format!(
                    "DIALOG#{id} button ordinal {button} out of range (valid 1..={} for {})",
                    request.buttons.as_str(),
                    request.buttons.count()
                ),
            ));
        }
        if request.requires_text() && text.is_none() {
            return Err(diag::recoverable(
                code::rt::CMD_SLOT,
                Boundary::Script,
                format!("DIALOG#{id} is a text input box; answer must include text (use Some(b\"\") for empty string)"),
            ));
        }
        let request = self.dialogs.remove(pos);

        if let Some(target) = &request.let_target {
            let var = self.canonical_var(target.var);
            self.store
                .write(var, &target.indices, &Value::Int(i64::from(button)))
                .map_err(|d| self.locate(d))?;
        }

        if request.input {
            if let (Some(target), Some(bytes)) = (&request.letstr_target, text) {
                let var = self.canonical_var(target.var);
                self.store
                    .write(var, &target.indices, &Value::Str(bytes.to_vec()))
                    .map_err(|d| self.locate(d))?;
            }
        }

        Ok(())
    }

    pub fn debug_jump_task(
        &mut self,
        task: &str,
        script_id: u32,
        pc: u32,
    ) -> Result<bool, VmError> {
        self.ensure_script(script_id)?;
        let count = self
            .tables
            .script(script_id)
            .map_or(0, |script| script.group_count());
        if pc as usize >= count {
            return Err(diag::fatal(
                code::rt::LABEL,
                Boundary::Script,
                format!(
                    "debug jump target s{script_id} pc={pc} exceeds the script's {count} groups"
                ),
            )
            .into());
        }
        let Some(st) = self.exec.get_mut(task) else {
            return Ok(false);
        };
        let from = (st.script_id, st.pc);
        **st = ExecState::new(script_id, pc);
        self.emit_flow(VmEvent::Jump {
            frame: self.frame(),
            script: from.0,
            pc: from.1,
            to_pc: pc,
            to_script: script_id,
            kind: crate::event::JumpKind::Gosub,
        });
        Ok(true)
    }

    pub fn script_position(&self, script_id: u32, pc: u32) -> Option<u32> {
        self.tables
            .script(script_id)
            .and_then(|script| script.source_position(pc as usize))
    }

    pub fn active_script_ids(&self, out: &mut Vec<u32>) {
        out.clear();
        for node in self.scheduler.nodes() {
            if !node.finished {
                out.push(node.script_id);
            }
        }
        out.sort_unstable();
        out.dedup();
    }

    #[must_use]
    pub fn prefetch_declarations(&self, window: usize) -> Vec<Vec<u8>> {
        let mut out: Vec<Vec<u8>> = Vec::new();
        if window == 0 {
            return out;
        }
        let mut seen_keys = std::collections::BTreeSet::new();
        let mut seen_scripts = std::collections::BTreeSet::new();
        let mut seen_labels = std::collections::BTreeSet::new();
        for node in self.scheduler.nodes() {
            if node.finished {
                continue;
            }

            let mut budget = 4096usize;
            self.scan_prefetch(
                node.script_id,
                window,
                0,
                &mut budget,
                &mut seen_scripts,
                &mut seen_labels,
                &mut seen_keys,
                &mut out,
            );
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn scan_prefetch(
        &self,
        script_id: u32,
        window: usize,
        depth: u32,
        budget: &mut usize,
        seen_scripts: &mut std::collections::BTreeSet<u32>,
        seen_labels: &mut std::collections::BTreeSet<(u16, u32)>,
        seen_keys: &mut std::collections::BTreeSet<Vec<u8>>,
        out: &mut Vec<Vec<u8>>,
    ) {
        if depth > 4 || *budget == 0 {
            return;
        }
        let Some(script) = self.tables.script(script_id) else {
            return;
        };
        if !seen_scripts.insert(script_id) {
            return;
        }
        let end = window.min(script.group_count());
        for pc in 0..end {
            if *budget == 0 {
                break;
            }
            *budget -= 1;
            let Some(group) = script.group(pc) else {
                break;
            };
            let Some(decl) = self.tables.boot.yscm.command(group.opcode) else {
                continue;
            };
            match decl.name.as_str() {
                "CG" => {
                    for rec in script.group_windows(pc) {
                        let Some(param) = decl.params.get(rec.slot as usize) else {
                            continue;
                        };
                        if param.name != "FILE" {
                            continue;
                        }
                        let Some(payload) = script.window_payload(rec) else {
                            continue;
                        };
                        let value = crate::expr::decode(payload)
                            .ok()
                            .and_then(|instrs| crate::expr::const_value_instrs(&instrs));
                        let Some(Value::Str(key)) = value else {
                            continue;
                        };
                        if key.is_empty() {
                            continue;
                        }
                        if seen_keys.insert(key.clone()) {
                            out.push(key);
                        }
                    }
                }
                "GOSUB" | "GO" => {
                    if let Some(label) = self.static_label(script, pc) {
                        let target = (label.script_id, label.pc);
                        if seen_labels.insert(target) {
                            self.scan_prefetch(
                                u32::from(label.script_id),
                                window,
                                depth + 1,
                                budget,
                                seen_scripts,
                                seen_labels,
                                seen_keys,
                                out,
                            );
                        }
                    }
                }
                _ => {}
            }
        }
    }

    pub(crate) fn static_label(
        &self,
        script: &crate::tables::ScriptFile,
        pc: usize,
    ) -> Option<crate::tables::Label> {
        let rec = script.group_windows(pc).first()?;
        let payload = script.window_payload(rec)?;
        let value = crate::expr::decode(payload)
            .ok()
            .and_then(|instrs| crate::expr::const_value_instrs(&instrs))?;
        let Value::Str(name) = value else {
            return None;
        };
        self.find_label(&name)
    }

    pub fn current_position(&self) -> (String, u32, String) {
        (
            self.script_name(self.cur_script),
            self.cur_pc,
            self.cur_task.clone(),
        )
    }

    pub fn take_profile_sites(&mut self, limit: usize) -> Vec<(String, u32, u32, u64)> {
        let mut rows: Vec<(String, u32, u32, u64)> = self
            .prof_sites
            .iter()
            .map(|(&(opcode, script, pc), &hits)| {
                let name = self
                    .tables
                    .boot
                    .yscm
                    .command(opcode)
                    .map(|decl| decl.name.clone())
                    .unwrap_or_else(|| format!("#{opcode}"));
                (name, script, pc, hits)
            })
            .collect();
        rows.sort_by(|a, b| b.3.cmp(&a.3).then_with(|| a.0.cmp(&b.0)));
        rows.truncate(limit);
        self.prof_sites.clear();
        rows
    }

    pub fn has_aux_source(&self) -> bool {
        self.aux.is_some()
    }

    pub(crate) fn find_label(&self, name: &[u8]) -> Option<crate::tables::Label> {
        self.tables.boot.labels.get_bytes(name).cloned()
    }

    pub(crate) fn find_label_target(&self, name: &[u8]) -> Option<LabelTarget> {
        let label = self.tables.boot.labels.get_bytes(name)?;
        Some(LabelTarget {
            script_id: u32::from(label.script_id),
            pc: label.pc,
            base_a: label.base_a,
            base_b: label.base_b,
        })
    }
}
