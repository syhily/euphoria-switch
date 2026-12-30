pub mod yusub;

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use crate::script::scenario::UnitKind;

#[must_use]
pub fn normalize_scenario_path(path: &str) -> String {
    let mut out = path.replace('\\', "/").to_ascii_lowercase();
    while let Some(rest) = out.strip_prefix("./") {
        out = rest.to_string();
    }
    while out.starts_with('/') {
        out.remove(0);
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ScenarioKey {
    pub file: String,
    pub line: u32,
}

impl ScenarioKey {
    #[must_use]
    pub fn new(file: &str, line: u32) -> Self {
        Self {
            file: normalize_scenario_path(file),
            line,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScenarioUnit {
    pub seq: u32,
    pub kind: UnitKind,
    pub name: Vec<u8>,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallArg {
    pub arg: u32,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiteralSegment {
    pub segment: u32,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct TranslationTable {
    pub(in crate::translation) words: BTreeMap<(u32, u32), Vec<u8>>,
    pub(in crate::translation) scenarios: BTreeMap<ScenarioKey, Vec<ScenarioUnit>>,
    pub(in crate::translation) scenario_files: BTreeSet<String>,
    pub(in crate::translation) calls: BTreeMap<(u32, u32), Vec<CallArg>>,
    pub(in crate::translation) literals: BTreeMap<(u32, u32, u16), Vec<LiteralSegment>>,
    pub(in crate::translation) literal_sites: BTreeSet<(u32, u32)>,
    pub(in crate::translation) speaker_name_prefixes: Vec<(Vec<u8>, Vec<u8>)>,
}

impl TranslationTable {
    pub fn iter_strings(&self) -> impl Iterator<Item = &[u8]> {
        self.words
            .values()
            .map(Vec::as_slice)
            .chain(self.scenarios.values().flatten().map(|unit| unit.bytes.as_slice()))
            .chain(self.calls.values().flatten().map(|arg| arg.bytes.as_slice()))
            .chain(self.literals.values().flatten().map(|segment| segment.bytes.as_slice()))
            .chain(
                self.speaker_name_prefixes
                    .iter()
                    .flat_map(|(name, prefix)| [name.as_slice(), prefix.as_slice()]),
            )
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
            && self.scenarios.is_empty()
            && self.calls.is_empty()
            && self.literals.is_empty()
            && self.speaker_name_prefixes.is_empty()
    }

    #[must_use]
    pub fn word_count(&self) -> usize {
        self.words.len()
    }

    #[must_use]
    pub fn scenario_count(&self) -> usize {
        self.scenarios.len()
    }

    #[must_use]
    pub fn call_count(&self) -> usize {
        self.calls.len()
    }

    pub fn insert_word(&mut self, script_id: u32, pc: u32, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            self.words.insert((script_id, pc), bytes);
        }
    }

    pub fn insert_scenario(&mut self, file: &str, line: u32, units: Vec<ScenarioUnit>) {
        if !units.is_empty() {
            let key = ScenarioKey::new(file, line);
            self.scenario_files.insert(key.file.clone());
            self.scenarios.insert(key, units);
        }
    }

    pub fn insert_call(&mut self, script_id: u32, pc: u32, arg: u32, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        let entries = self.calls.entry((script_id, pc)).or_default();
        if let Some(existing) = entries.iter_mut().find(|entry| entry.arg == arg) {
            existing.bytes = bytes;
        } else {
            entries.push(CallArg { arg, bytes });
            entries.sort_by_key(|entry| entry.arg);
        }
    }

    pub fn insert_literal(&mut self, script_id: u32, pc: u32, window: u16, segment: u32, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        self.literal_sites.insert((script_id, pc));
        let entries = self.literals.entry((script_id, pc, window)).or_default();
        if let Some(existing) = entries.iter_mut().find(|entry| entry.segment == segment) {
            existing.bytes = bytes;
        } else {
            entries.push(LiteralSegment { segment, bytes });
            entries.sort_by_key(|entry| entry.segment);
        }
    }

    #[must_use]
    pub fn literals_for(&self, script_id: u32, pc: u32) -> Vec<(u16, Vec<LiteralSegment>)> {
        if !self.literal_sites.contains(&(script_id, pc)) {
            return Vec::new();
        }
        self.literals
            .iter()
            .filter(|((sid, at, _), _)| *sid == script_id && *at == pc)
            .map(|((_, _, window), entries)| (*window, entries.clone()))
            .collect()
    }

    #[must_use]
    pub fn literals_count(&self) -> usize {
        self.literals.len()
    }

    #[must_use]
    pub fn has_literals(&self, script_id: u32, pc: u32) -> bool {
        self.literal_sites.contains(&(script_id, pc))
    }

    #[must_use]
    pub fn has_call(&self, script_id: u32, pc: u32) -> bool {
        self.calls.contains_key(&(script_id, pc))
    }

    pub fn lookup_word(&self, script_id: u32, pc: u32) -> Option<Vec<u8>> {
        self.words.get(&(script_id, pc)).cloned()
    }

    pub fn lookup_call_arg(&self, script_id: u32, pc: u32, arg: u32) -> Option<&[u8]> {
        let entries = self.calls.get(&(script_id, pc))?;
        let entry = entries.iter().find(|entry| entry.arg == arg)?;
        Some(entry.bytes.as_slice())
    }

    pub fn insert_speaker_name_prefix(&mut self, match_prefix: Vec<u8>, display_prefix: Vec<u8>) {
        if match_prefix.is_empty() || match_prefix == display_prefix {
            return;
        }
        if let Some(entry) = self
            .speaker_name_prefixes
            .iter_mut()
            .find(|(existing, _)| *existing == match_prefix)
        {
            entry.1 = display_prefix;
        } else {
            self.speaker_name_prefixes.push((match_prefix, display_prefix));
            self.speaker_name_prefixes
                .sort_by(|(a, _), (b, _)| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        }
    }

    #[must_use]
    pub fn speaker_name_prefixes(&self) -> &[(Vec<u8>, Vec<u8>)] {
        &self.speaker_name_prefixes
    }
}
