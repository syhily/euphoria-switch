use crate::Value;
use crate::vm::Vm;
impl Vm {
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

    pub fn has_aux_source(&self) -> bool {
        self.aux.is_some()
    }
}
