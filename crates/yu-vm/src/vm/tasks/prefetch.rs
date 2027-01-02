use yu_model::value::Value;

use crate::vm::Vm;

pub(crate) struct PrefetchScanState<'a> {
    pub depth: u32,
    pub budget: &'a mut usize,
    pub seen_scripts: &'a mut std::collections::BTreeSet<(u32, u32)>,
    pub seen_labels: &'a mut std::collections::BTreeSet<(u16, u32)>,
    pub seen_keys: &'a mut std::collections::BTreeSet<Vec<u8>>,
    pub seen_texts: &'a mut std::collections::BTreeSet<Vec<u8>>,
    pub out: &'a mut PrefetchScan,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct PrefetchScan {
    pub keys: Vec<Vec<u8>>,
    pub texts: Vec<Vec<u8>>,
}

impl Vm {
    #[must_use]
    pub fn prefetch_declarations(&self, window: usize) -> Vec<Vec<u8>> {
        self.prefetch_scan(window).keys
    }

    #[must_use]
    pub fn prefetch_scan(&self, window: usize) -> PrefetchScan {
        let mut out = PrefetchScan::default();
        if window == 0 {
            return out;
        }
        let mut seen_keys = std::collections::BTreeSet::new();
        let mut seen_scripts = std::collections::BTreeSet::new();
        let mut seen_labels = std::collections::BTreeSet::new();
        let mut seen_texts = std::collections::BTreeSet::new();
        for node in self.scheduler.nodes() {
            if node.finished {
                continue;
            }

            let mut budget = 4096usize;
            self.scan_prefetch(
                node.script_id,
                node.pc,
                window,
                PrefetchScanState {
                    depth: 0,
                    budget: &mut budget,
                    seen_scripts: &mut seen_scripts,
                    seen_labels: &mut seen_labels,
                    seen_keys: &mut seen_keys,
                    seen_texts: &mut seen_texts,
                    out: &mut out,
                },
            );
        }
        out
    }

    pub(crate) fn scan_prefetch(&self, script_id: u32, start: u32, window: usize, params: PrefetchScanState<'_>) {
        let PrefetchScanState {
            depth,
            budget,
            seen_scripts,
            seen_labels,
            seen_keys,
            seen_texts,
            out,
        } = params;
        if depth > 4 || *budget == 0 {
            return;
        }
        let Some(script) = self.tables.script(script_id) else {
            return;
        };
        if !seen_scripts.insert((script_id, start)) {
            return;
        }
        let start = start as usize;
        let end = start.saturating_add(window).min(script.group_count());
        for pc in start..end {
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
                        let value = yu_model::expr::decode(payload)
                            .ok()
                            .and_then(|instrs| yu_model::expr::const_value_instrs(&instrs));
                        let Some(Value::Str(key)) = value else {
                            continue;
                        };
                        if key.is_empty() {
                            continue;
                        }
                        if seen_keys.insert(key.clone()) {
                            out.keys.push(key);
                        }
                    }
                }
                "_" | "WORD" => {
                    for rec in script.group_windows(pc) {
                        let Some(payload) = script.window_payload(rec) else {
                            continue;
                        };
                        let value = yu_model::expr::decode(payload)
                            .ok()
                            .and_then(|instrs| yu_model::expr::const_value_instrs(&instrs));
                        let Some(Value::Str(text)) = value else {
                            continue;
                        };
                        if !text.is_empty() && seen_texts.insert(text.clone()) {
                            out.texts.push(text);
                        }
                    }
                    if decl.name == "WORD"
                        && let Some(translated) = self
                            .script_text
                            .translation
                            .as_ref()
                            .and_then(|table| table.lookup_word(script_id, pc as u32))
                        && !translated.is_empty()
                        && seen_texts.insert(translated.clone())
                    {
                        out.texts.push(translated);
                    }
                }
                "GOSUB" | "GO" => {
                    if let Some(label) = self.static_label(script, pc) {
                        let target = (label.script_id, label.pc);
                        if seen_labels.insert(target) {
                            self.scan_prefetch(
                                u32::from(label.script_id),
                                label.pc,
                                window,
                                PrefetchScanState {
                                    depth: depth + 1,
                                    budget,
                                    seen_scripts,
                                    seen_labels,
                                    seen_keys,
                                    seen_texts,
                                    out,
                                },
                            );
                        }
                    }
                }
                _ => {}
            }
        }
    }
}
