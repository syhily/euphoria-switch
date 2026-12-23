use std::collections::BTreeMap;
use std::collections::BTreeSet;

use yu_diag::Diag;
use yu_format::json::Value;
use yu_format::text::TunnelTable;
use yu_format::translation::ScenarioUnit;
use yu_format::translation::TranslationTable;
use yu_vfs::DataSource;

use crate::compile::LoadedTranslation;
use crate::compile::Pending;
use crate::compile::PendingTarget;
use crate::compile::TranslationReport;
use crate::compile::allocate_tunnel;
use crate::compile::collect_source_pairs;
use crate::compile::encode_text;
use crate::compile::err;
use crate::compile::read::read_characters;
use crate::compile::read::read_choices;
use crate::compile::read::read_literals;
use crate::compile::read::read_text;

pub fn compile_dir(
    input: &std::path::Path,
    source: &dyn DataSource,
    script_key: [u8; 4],
    true_names: bool,
) -> Result<LoadedTranslation, Diag> {
    let document = crate::pack_value(input).map_err(err)?;
    compile(
        &document,
        input.display().to_string().as_str(),
        source,
        script_key,
        true_names,
    )
}

pub fn compile(
    document: &Value,
    label: &str,
    source: &dyn DataSource,
    script_key: [u8; 4],
    true_names: bool,
) -> Result<LoadedTranslation, Diag> {
    let schema = document.get("schema").and_then(Value::as_str).unwrap_or("");
    if schema != "yuris-translate-1" && schema != "yuris-translate-2" {
        return Err(err(format!(
            "the schema of translation file {label} is not `yuris-translate-1` or `yuris-translate-2`",
        )));
    }

    let mut report = TranslationReport::default();
    let mut pending = Vec::new();
    let mut speaker_pairs = Vec::new();
    read_characters(
        document,
        schema,
        &mut pending,
        &mut speaker_pairs,
        &mut report,
        true_names,
    )?;
    read_choices(document, &mut pending, &mut report)?;
    read_literals(document, &mut pending)?;
    read_text(document, &mut pending, &mut report)?;

    let before = pending.len();
    let mut winners: Vec<Pending> = Vec::with_capacity(pending.len());
    let mut seen: BTreeSet<PendingTarget> = BTreeSet::new();
    for entry in pending.drain(..).rev() {
        if seen.insert(entry.target.clone()) {
            winners.push(entry);
        }
    }
    winners.reverse();
    let pending = winners;
    if pending.len() != before {
        report.warnings.push(format!(
            "translation source has {} same-position entries overwritten; only the final effective entry is encoded",
            before - pending.len()
        ));
    }

    let chars: BTreeSet<char> = pending
        .iter()
        .flat_map(|entry| entry.text.chars())
        .filter(|ch| yu_format::codec::encode_char(*ch).is_none())
        .collect();
    let mut tunnel = None;
    if !chars.is_empty() {
        let used = collect_source_pairs(source, script_key)?;
        let (pairs, mapping) = allocate_tunnel(chars.iter().copied(), None, &used)?;
        let table = TunnelTable::from_pairs(pairs.iter().copied())
            .map_err(|d| err(format!("failed to build the extended tunnel table: {d}")))?;
        report.tunnel_chars = pairs.len();
        tunnel = Some(table);

        if let Some(table) = tunnel.as_ref() {
            for (ch, pair) in &mapping {
                if table.char_for(*pair) != Some(*ch) {
                    return Err(err(format!(
                        "tunnel assignment self-check failed: U+{:04X} is not mapped to {:02X}{:02X}",
                        u32::from(*ch),
                        pair[0],
                        pair[1]
                    )));
                }
            }
        }
    }

    let mut table = TranslationTable::default();
    let mut scenario_map: BTreeMap<(String, u32), Vec<ScenarioUnit>> = BTreeMap::new();
    for entry in pending {
        let encoded = encode_text(&entry.text, tunnel.as_ref(), &entry.origin, &mut report)?;
        report.encoded_bytes += encoded.len();
        match entry.target {
            PendingTarget::Word { script_id, pc } => {
                table.insert_word(script_id, pc, encoded);
                report.words += 1;
            }
            PendingTarget::Call { script_id, pc, arg } => {
                table.insert_call(script_id, pc, arg, encoded);
            }
            PendingTarget::Literal {
                script_id,
                pc,
                window,
                segment,
            } => {
                table.insert_literal(script_id, pc, window, segment, encoded);
                report.literals += 1;
            }
            PendingTarget::Scenario {
                file,
                line,
                seq,
                kind,
                macro_name,
            } => {
                scenario_map.entry((file, line)).or_default().push(ScenarioUnit {
                    seq,
                    kind,
                    name: macro_name,
                    bytes: encoded,
                });
            }
        }
    }
    for ((file, line), mut units) in scenario_map {
        units.sort_by_key(|unit| unit.seq);
        let before = units.len();
        units.dedup_by_key(|unit| unit.seq);
        if units.len() != before {
            report.warnings.push(format!(
                "scenario {file} line {line}: duplicate seq; keeping the first {} entries",
                units.len()
            ));
        }
        let unit_count = units.len();
        table.insert_scenario(&file, line, units);
        report.scenario_lines += 1;
        report.scenario_units += unit_count;
    }
    let mut seen_prefixes = std::collections::BTreeSet::new();
    for (match_text, display_text) in speaker_pairs {
        if !seen_prefixes.insert((match_text.clone(), display_text.clone())) {
            continue;
        }
        let match_bytes = encode_text(&match_text, tunnel.as_ref(), "character prefix match", &mut report)?;
        let display_bytes = encode_text(&display_text, tunnel.as_ref(), "character prefix display", &mut report)?;
        table.insert_speaker_name_prefix(match_bytes, display_bytes);
    }
    report.call_sites = table.call_count();
    Ok(LoadedTranslation { table, tunnel, report })
}

pub fn open_game_source(root: &std::path::Path) -> Result<Box<dyn DataSource>, String> {
    use std::io::Read;

    fn has_ypf_magic(path: &std::path::Path) -> bool {
        let Ok(mut file) = std::fs::File::open(path) else {
            return false;
        };
        let mut magic = [0u8; 4];
        file.read_exact(&mut magic).is_ok() && &magic == b"YPF\0"
    }

    let root = if root.is_file() {
        root.parent().unwrap_or_else(|| std::path::Path::new(".")).to_path_buf()
    } else {
        root.to_path_buf()
    };
    let data_root = if root.join("data").is_dir() {
        root.join("data")
    } else {
        root.clone()
    };
    let mut dirs = Vec::new();
    for base in [&data_root, &root] {
        for candidate in [base.clone(), base.join("pac")] {
            if !dirs.contains(&candidate) {
                dirs.push(candidate);
            }
        }
    }
    let mut packs = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<_> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("ypf")))
            .collect();
        files.sort();
        for path in files {
            if !packs.contains(&path) && has_ypf_magic(&path) {
                packs.push(path);
            }
        }
    }
    packs.sort();
    let mut mount = yu_vfs::Mount::new();
    for path in packs {
        let source = yu_vfs::YpfSource::open(&path).map_err(|d| format!("open {}: {d}", path.display()))?;
        mount.push(Box::new(source));
    }
    for dir in [&data_root, &data_root.join("resources")] {
        if dir.is_dir() {
            let source = yu_vfs::DirSource::open(dir).map_err(|d| format!("open {}: {d}", dir.display()))?;
            mount.push(Box::new(source));
        }
    }
    Ok(Box::new(mount))
}
