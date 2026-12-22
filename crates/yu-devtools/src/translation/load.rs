use std::collections::BTreeMap;
use std::collections::BTreeSet;

use yu_diag::Diag;
use yu_engine::patch::PatchProfile;
use yu_format::Codec;
use yu_format::json::Value;
use yu_format::text::DisplayConfig;
use yu_format::text::TunnelTable;
use yu_vfs::DataSource;
use yu_vm::translation::ScenarioUnit;
use yu_vm::translation::TranslationTable;

use crate::translation::LoadedTranslation;
use crate::translation::Pending;
use crate::translation::PendingTarget;
use crate::translation::TranslationReport;
use crate::translation::allocate_tunnel;
use crate::translation::collect_source_pairs;
use crate::translation::encode_text;
use crate::translation::err;
use crate::translation::read::read_characters;
use crate::translation::read::read_choices;
use crate::translation::read::read_literals;
use crate::translation::read::read_text;

pub fn compile_dir(
    input: &std::path::Path,
    profile: &PatchProfile,
    source: &dyn DataSource,
    script_key: [u8; 4],
    true_names: bool,
) -> Result<LoadedTranslation, Diag> {
    let (document, _) = yu_translate::pack_value(input).map_err(err)?;
    compile(
        &document,
        input.display().to_string().as_str(),
        profile,
        source,
        script_key,
        true_names,
    )
}

pub fn compile(
    document: &Value,
    label: &str,
    profile: &PatchProfile,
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
    let codec = profile.text_default;
    let mut pending = Vec::new();
    read_characters(document, schema, &mut pending, &mut report, true_names)?;
    read_choices(document, &mut pending, &mut report)?;
    read_literals(document, &mut pending)?;
    read_text(document, &mut pending, &mut report)?;

    pending.sort_by_key(|entry| u8::from(entry.codec.is_none() || entry.codec == Some(codec)));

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

    let mut chars: BTreeSet<char> = BTreeSet::new();
    if codec != Codec::Utf8 {
        for entry in &pending {
            for ch in entry.text.chars() {
                if codec.encode_char(ch).is_none() {
                    chars.insert(ch);
                }
            }
        }
    }
    let mut tunnel = profile.tunnel.clone();
    if !chars.is_empty() {
        if codec != Codec::Cp932 {
            let mut detail = String::new();
            for entry in &pending {
                for ch in entry.text.chars() {
                    if codec.encode_char(ch).is_none() {
                        detail.push_str(&format!(
                            "\n  {}: U+{:04X} ({ch:?}) cannot be encoded in {}",
                            entry.origin,
                            u32::from(ch),
                            codec.as_str()
                        ));
                    }
                }
            }
            return Err(err(format!(
                "the translated text has {} characters not encodable in {}; switch to a GBK/Big5/CP949/CP1252/UTF-8 patch or the CP932+tunnel route{detail}",
                chars.len(),
                codec.as_str()
            )));
        }
        let used = collect_source_pairs(source, script_key)?;
        let (pairs, mapping) = allocate_tunnel(chars.iter().copied(), tunnel.as_ref(), &used)?;
        let mut all_pairs: Vec<([u8; 2], char)> = Vec::new();
        if let Some(base) = tunnel.as_ref() {
            all_pairs.extend(base.pairs());
        }
        all_pairs.extend(pairs.iter().copied());
        let table = TunnelTable::from_pairs(all_pairs)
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
        let encoded = encode_text(&entry.text, codec, tunnel.as_ref(), &entry.origin, &mut report)?;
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
    report.call_sites = table.call_count();
    Ok(LoadedTranslation {
        table,
        display: DisplayConfig {
            default: codec,
            tunnel,
            transform: None,
        },
        report,
    })
}
