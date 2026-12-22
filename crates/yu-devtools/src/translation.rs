mod load;
mod read;

use std::collections::BTreeMap;
use std::collections::BTreeSet;

pub use load::compile;
pub use load::compile_dir;
use yu_diag::Boundary;
use yu_diag::Diag;
use yu_format::Codec;
use yu_format::json::Value;
use yu_format::script::scenario::UnitKind;
use yu_format::text::DisplayConfig;
use yu_format::text::TunnelTable;
use yu_model::code::table;
use yu_model::tables::VarInit;
use yu_vfs::DataSource;
use yu_vm::TableSet;
use yu_vm::translation::TranslationTable;

pub(crate) fn err(detail: String) -> Diag {
    Diag::fatal(table::INCOMPLETE, Boundary::Data).with_detail(detail)
}

#[derive(Clone, Debug)]
pub struct LoadedTranslation {
    pub table: TranslationTable,
    pub display: DisplayConfig,
    pub report: TranslationReport,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TranslationReport {
    pub words: usize,
    pub scenario_lines: usize,
    pub scenario_units: usize,
    pub characters: usize,
    pub choices: usize,
    pub literals: usize,
    pub call_sites: usize,
    pub tunnel_chars: usize,
    pub encoded_bytes: usize,
    pub warnings: Vec<String>,
}

impl TranslationReport {
    #[must_use]
    pub fn summary(&self) -> String {
        format!(
            "words={} scenario_lines={} scenario_units={} characters={} choices={} literals={} calls={} tunnel=+{} bytes={} warnings={}",
            self.words,
            self.scenario_lines,
            self.scenario_units,
            self.characters,
            self.choices,
            self.literals,
            self.call_sites,
            self.tunnel_chars,
            self.encoded_bytes,
            self.warnings.len()
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum PendingTarget {
    Word {
        script_id: u32,
        pc: u32,
    },
    Scenario {
        file: String,
        line: u32,
        seq: u32,
        kind: UnitKind,
        macro_name: Vec<u8>,
    },
    Call {
        script_id: u32,
        pc: u32,
        arg: u32,
    },
    Literal {
        script_id: u32,
        pc: u32,
        window: u16,
        segment: u32,
    },
}

struct Pending {
    origin: String,
    target: PendingTarget,
    text: String,
    codec: Option<Codec>,
}

fn entry_codec(item: &Value) -> Option<Codec> {
    item.get("codec")
        .and_then(Value::as_str)
        .and_then(|name| Codec::from_name(name).ok())
}

fn split_name_segments(text: &str) -> (&str, &str) {
    match text.split_once('／') {
        Some((left, right)) => (left, right),
        None => (text, ""),
    }
}

pub fn encode_text(
    text: &str,
    codec: Codec,
    tunnel: Option<&TunnelTable>,
    origin: &str,
    report: &mut TranslationReport,
) -> Result<Vec<u8>, Diag> {
    if codec == Codec::Utf8 {
        return Ok(text.as_bytes().to_vec());
    }
    let mut out = Vec::with_capacity(text.len());
    for ch in text.chars() {
        if let Some(unit) = codec.encode_char(ch) {
            if unit < 0x100 {
                out.push(unit as u8);
            } else {
                out.push((unit & 0xff) as u8);
                out.push((unit >> 8) as u8);
            }
            continue;
        }
        if let Some(pair) = tunnel.and_then(|table| table.encode_char(ch)) {
            out.extend_from_slice(&pair);
            continue;
        }
        let message = format!(
            "{origin}: U+{:04X} ({ch:?}) cannot be encoded in {} or the tunnel table",
            u32::from(ch),
            codec.as_str()
        );
        report.warnings.push(message.clone());
        return Err(err(message));
    }
    Ok(out)
}

fn valid_cp932_pair(pair: [u8; 2]) -> bool {
    matches!(pair[0], 0x81..=0x9F | 0xE0..=0xFC) && matches!(pair[1], 0x40..=0x7E | 0x80..=0xFC)
}

pub fn valid_tunnel_pair(pair: [u8; 2]) -> bool {
    let lead = matches!(pair[0], 0x81..=0x9F | 0xE0..=0xFC);
    let standard = matches!(pair[1], 0x40..=0x7E | 0x80..=0xFC);
    let low = (0x01..=0x3f).contains(&pair[1]) && !matches!(pair[1], 0x09 | 0x0a | 0x0d | 0x20 | 0x2c);
    lead && (standard || low)
}

fn collect_source_pairs(source: &dyn DataSource, script_key: [u8; 4]) -> Result<BTreeSet<[u8; 2]>, Diag> {
    let mut used = BTreeSet::new();
    let mut tables = TableSet::load(source, script_key)
        .map_err(|d| err(format!("translation tunnel scan: failed to load the tables {d}")))?;
    let ids: Vec<u32> = tables
        .boot
        .scripts
        .entries
        .iter()
        .filter(|entry| entry.var_count != u32::MAX && entry.label_count != u32::MAX)
        .map(|entry| entry.index)
        .collect();
    for script_id in ids {
        let script = tables.load_script(source, script_id).map_err(|d| {
            err(format!(
                "translation tunnel scan: failed to load script {script_id}: {d}"
            ))
        })?;
        for window in &script.windows {
            if let Some(payload) = script.window_payload(window) {
                collect_pairs(payload, &mut used);
            }
        }
    }
    for record in &tables.boot.vars.records {
        if let VarInit::Str(bytes) = &record.init {
            collect_pairs(bytes, &mut used);
        }
    }
    drop(tables);
    collect_scenario_pairs(source, &mut used)?;
    Ok(used)
}

fn collect_scenario_pairs(source: &dyn DataSource, used: &mut BTreeSet<[u8; 2]>) -> Result<(), Diag> {
    let mut dirs = Vec::new();
    yu_engine::project::scenario_walk::find_scenario_dirs(source, &[], "", 0, None, &mut dirs)
        .map_err(|e| err(e.to_string()))?;
    for (dir_name, dir_bytes) in dirs {
        let mut files = Vec::new();
        yu_engine::project::scenario_walk::walk_files(source, &dir_bytes, &dir_name, 0, &mut files)
            .map_err(|e| err(e.to_string()))?;
        for (_rel, name_bytes) in files {
            let key = yu_vfs::LookupKey::new(&name_bytes, yu_engine::project::CODEC)
                .map_err(|e| err(format!("translation tunnel scan: invalid script key {e}")))?;
            match source.open(&key) {
                Ok(bytes) => collect_pairs(&bytes, used),
                Err(diag) => {
                    return Err(err(format!(
                        "translation tunnel scan: failed to read script {}: {diag}",
                        String::from_utf8_lossy(&name_bytes)
                    )));
                }
            }
        }
    }
    Ok(())
}

pub fn collect_pairs(bytes: &[u8], used: &mut BTreeSet<[u8; 2]>) {
    for pair in bytes.windows(2) {
        let lead = pair[0];
        if matches!(lead, 0x81..=0x9F | 0xE0..=0xFC) && valid_cp932_pair([lead, pair[1]]) {
            used.insert([lead, pair[1]]);
        }
    }
}

type TunnelAllocation = (Vec<([u8; 2], char)>, BTreeMap<char, [u8; 2]>);

pub fn allocate_tunnel(
    chars: impl Iterator<Item = char>,
    base: Option<&TunnelTable>,
    source_pairs: &BTreeSet<[u8; 2]>,
) -> Result<TunnelAllocation, Diag> {
    let mut used = source_pairs.clone();
    if let Some(base) = base {
        used.extend(base.pairs().map(|(pair, _)| pair));
    }
    let mut mapping = BTreeMap::new();
    let mut allocated = Vec::new();
    let mut next = 0usize;
    for ch in chars {
        if let Some(pair) = base.and_then(|table| table.encode_char(ch)) {
            mapping.insert(ch, pair);
            continue;
        }
        let mut chosen = None;
        while next <= 200_000 {
            let pair = yu_format::text::idx_to_code_point(next);
            next += 1;
            if !valid_tunnel_pair(pair) || used.contains(&pair) {
                continue;
            }
            chosen = Some(pair);
            break;
        }
        let Some(pair) = chosen else {
            return Err(err(format!(
                "tunnel code space exhausted: character U+{:04X} ({ch:?}) has no free CP932 double-byte pair",
                u32::from(ch)
            )));
        };
        used.insert(pair);
        mapping.insert(ch, pair);
        allocated.push((pair, ch));
    }
    Ok((allocated, mapping))
}
