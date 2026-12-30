mod load;
mod read;

use std::collections::BTreeMap;
use std::collections::BTreeSet;

pub use load::compile;
pub use load::compile_dir;
pub use load::open_game_source;
use yu_diag::Boundary;
use yu_diag::Diag;
use yu_format::script::scenario::UnitKind;
use yu_format::text::TunnelTable;
use yu_format::translation::TranslationTable;
use yu_model::tables::ScriptFile;
use yu_model::tables::VarImage;
use yu_model::tables::VarInit;
use yu_vfs::DataSource;
use yu_vfs::EntryKind;
use yu_vfs::LookupKey;

pub(crate) fn err(detail: String) -> Diag {
    Diag::fatal(yu_model::code::table::INCOMPLETE, Boundary::Data).with_detail(detail)
}

#[derive(Clone, Debug)]
pub struct LoadedTranslation {
    pub table: TranslationTable,
    pub tunnel: Option<TunnelTable>,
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
}

fn split_name_segments(text: &str) -> (&str, &str) {
    match text.split_once('／') {
        Some((left, right)) => (left, right),
        None => (text, ""),
    }
}

pub fn encode_text(
    text: &str,
    tunnel: Option<&TunnelTable>,
    origin: &str,
    report: &mut TranslationReport,
) -> Result<Vec<u8>, Diag> {
    let mut out = Vec::with_capacity(text.len());
    for ch in text.chars() {
        if let Some(unit) = yu_format::codec::encode_char(ch) {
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
            "{origin}: U+{:04X} ({ch:?}) cannot be encoded in cp932 or the tunnel table",
            u32::from(ch)
        );
        report.warnings.push(message.clone());
        return Err(err(message));
    }
    Ok(out)
}

fn valid_cp932_pair(pair: [u8; 2]) -> bool {
    matches!(pair[0], 0x81..=0x9F | 0xE0..=0xFC) && matches!(pair[1], 0x40..=0x7E | 0x80..=0xFC)
}

fn collect_source_pairs(source: &dyn DataSource, script_key: [u8; 4]) -> Result<BTreeSet<[u8; 2]>, Diag> {
    let mut used = BTreeSet::new();
    let ysc_bytes = read_table_file(source, b"ysbin/ysc.ybn")?;
    let yscm =
        yu_format::script::yscm::CommandTable::parse(&ysc_bytes, b"ysbin/ysc.ybn").map_err(|d| err(d.to_string()))?;
    let ysv_bytes = read_table_file(source, b"ysbin/ysv.ybn")?;
    let vars = VarImage::from_format(
        yu_format::script::ysvr::VarDecls::parse(&ysv_bytes, b"ysbin/ysv.ybn").map_err(|d| err(d.to_string()))?,
    )
    .map_err(|d| err(d.to_string()))?;
    for record in &vars.records {
        if let VarInit::Str(bytes) = &record.init {
            collect_pairs(bytes, &mut used);
        }
    }
    let list_bytes = read_table_file(source, b"ysbin/yst_list.ybn")?;
    let list = yu_format::script::ystl::ScriptList::parse(&list_bytes, b"ysbin/yst_list.ybn")
        .map_err(|d| err(d.to_string()))?;
    for entry in &list.entries {
        if entry.var_count == u32::MAX || entry.label_count == u32::MAX {
            continue;
        }
        let name = format!("ysbin/yst{:05}.ybn", entry.index);
        let bytes = source
            .open(&LookupKey::new(name.as_bytes()).map_err(|d| err(d.to_string()))?)
            .map_err(|d| {
                err(format!(
                    "translation tunnel scan: failed to load script {}: {d}",
                    entry.index
                ))
            })?;
        let script = ScriptFile::parse_with_table(entry.index, &bytes, script_key, &yscm).map_err(|d| {
            err(format!(
                "translation tunnel scan: failed to parse script {}: {d}",
                entry.index
            ))
        })?;
        for window in &script.windows {
            if let Some(payload) = script.window_payload(window) {
                collect_pairs(payload, &mut used);
            }
        }
    }
    collect_scenario_pairs(source, &mut used)?;
    Ok(used)
}

pub(crate) fn read_table_file(source: &dyn DataSource, path: &[u8]) -> Result<Vec<u8>, Diag> {
    let key = LookupKey::new(path).map_err(|d| err(d.to_string()))?;
    source.open(&key).map_err(|d| err(d.to_string()))
}

fn collect_scenario_pairs(source: &dyn DataSource, used: &mut BTreeSet<[u8; 2]>) -> Result<(), Diag> {
    let mut dirs = Vec::new();
    find_scenario_dirs(source, &[], 0, &mut dirs)?;
    for (dir_name, dir_bytes) in dirs {
        let mut files = Vec::new();
        walk_files(source, &dir_bytes, &dir_name, 0, &mut files)?;
        for (_rel, name_bytes) in files {
            let key = LookupKey::new(&name_bytes).map_err(|d| err(d.to_string()))?;
            let bytes = source.open(&key).map_err(|d| {
                err(format!(
                    "translation tunnel scan: failed to read script {}: {d}",
                    dir_name
                ))
            })?;
            collect_pairs(&bytes, used);
        }
    }
    Ok(())
}

fn is_scenario_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "scenario" || lower.ends_with("_scenario")
}

pub(crate) fn find_scenario_dirs(
    source: &dyn DataSource,
    dir_bytes: &[u8],
    depth: usize,
    out: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), Diag> {
    if depth > 3 {
        return Ok(());
    }
    let key = if dir_bytes.is_empty() {
        LookupKey::root()
    } else {
        LookupKey::new(dir_bytes).map_err(|d| err(d.to_string()))?
    };
    let entries = match source.list(&key) {
        Ok(entries) => entries,
        Err(diag) if diag.is_missing() => return Ok(()),
        Err(diag) => return Err(err(format!("failed to list scenario dir: {diag}"))),
    };
    for entry in entries {
        if !matches!(entry.kind, EntryKind::Dir) {
            continue;
        }
        let name = yu_format::codec::decode_lossy(&entry.name)
            .0
            .into_iter()
            .collect::<String>();
        let mut child = dir_bytes.to_vec();
        if !child.is_empty() {
            child.push(b'/');
        }
        child.extend_from_slice(&entry.name);
        let child_display = if dir_bytes.is_empty() {
            name.clone()
        } else {
            format!("{}/{}", String::from_utf8_lossy(dir_bytes), name)
        };
        let mut marker = child.clone();
        marker.extend_from_slice(b"/manifest.json");
        if LookupKey::new(&marker).is_ok_and(|k| source.exists(&k)) {
            continue;
        }
        if is_scenario_dir(&name) {
            out.push((child_display, child));
        } else {
            find_scenario_dirs(source, &child, depth + 1, out)?;
        }
    }
    Ok(())
}

pub(crate) fn walk_files(
    source: &dyn DataSource,
    dir_bytes: &[u8],
    dir_display: &str,
    depth: usize,
    out: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), Diag> {
    if depth > 3 {
        return Ok(());
    }
    let key = LookupKey::new(dir_bytes).map_err(|d| err(d.to_string()))?;
    let entries = match source.list(&key) {
        Ok(entries) => entries,
        Err(diag) if diag.is_missing() => return Ok(()),
        Err(diag) => return Err(err(format!("failed to list {dir_display}: {diag}"))),
    };
    for entry in entries {
        let mut child = dir_bytes.to_vec();
        child.push(b'/');
        child.extend_from_slice(&entry.name);
        let name = yu_format::codec::decode_lossy(&entry.name)
            .0
            .into_iter()
            .collect::<String>();
        let child_display = format!("{dir_display}/{name}");
        match entry.kind {
            EntryKind::Dir => walk_files(source, &child, &child_display, depth + 1, out)?,
            EntryKind::File if child_display.to_ascii_lowercase().ends_with(".txt") => {
                out.push((child_display, child));
            }
            EntryKind::File => {}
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
            if TunnelTable::from_pairs([(pair, '\0')]).is_err() || used.contains(&pair) {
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
