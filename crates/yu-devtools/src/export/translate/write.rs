mod json_file;

use std::collections::BTreeMap;
use std::path::Path;

pub(crate) use json_file::TranslateJsonRows;
use yu_engine::Failure;
use yu_engine::project::Project;
use yu_format::json;
use yu_format::json::Value;

use crate::export::BOM;
use crate::export::ExportOptions;
use crate::export::ExportReport;
use crate::export::translate::csv_escape;

pub(crate) fn write_text(path: &Path, text: &str) -> Result<(), Failure> {
    let mut bytes = Vec::with_capacity(text.len() + 3);
    bytes.extend_from_slice(BOM);
    bytes.extend_from_slice(text.as_bytes());
    std::fs::write(path, bytes).map_err(|e| Failure::runtime(format!("failed to write {}: {e}", path.display())))
}
pub(crate) fn write_csv<const N: usize>(path: &Path, header: &[&str; N], rows: &[[String; N]]) -> Result<(), Failure> {
    let mut text = String::new();
    text.push_str(&header.iter().map(|h| csv_escape(h)).collect::<Vec<_>>().join(","));
    text.push_str("\r\n");
    for row in rows {
        text.push_str(&row.iter().map(|field| csv_escape(field)).collect::<Vec<_>>().join(","));
        text.push_str("\r\n");
    }
    write_text(path, &text)
}
pub(crate) fn write_manifest(
    project: &Project,
    out: &Path,
    options: &ExportOptions,
    report: &ExportReport,
) -> Result<(), Failure> {
    let mut root = BTreeMap::new();
    root.insert("schema".into(), Value::String("yuris-export-1".into()));
    root.insert(
        "project_root".into(),
        Value::String(project.root().display().to_string()),
    );
    root.insert(
        "data_root".into(),
        Value::String(project.data_root().display().to_string()),
    );
    root.insert("text_codec".into(), Value::String(report.text_codec.as_str().into()));
    root.insert(
        "text_codec_source".into(),
        Value::String(report.text_codec_source.clone()),
    );
    root.insert("text_tunnel".into(), Value::Bool(report.text_tunnel));
    if let Some((cp932, gbk)) = report.text_codec_scores {
        let mut scores = BTreeMap::new();
        scores.insert("cp932".into(), Value::Number(cp932));
        scores.insert("gbk".into(), Value::Number(gbk));
        root.insert("text_codec_scores".into(), Value::Object(scores));
    }
    root.insert("script_key".into(), Value::String(report.script_key_hex.clone()));
    root.insert(
        "script_key_source".into(),
        Value::String(report.script_key_source.clone()),
    );
    root.insert("include_literals".into(), Value::Bool(options.include_literals));
    let mut counts = BTreeMap::new();
    counts.insert("scripts".into(), Value::Number(report.scripts as f64));
    counts.insert("text_units".into(), Value::Number(report.text_units as f64));
    counts.insert("literal_units".into(), Value::Number(report.literal_units as f64));
    counts.insert("literal_skipped".into(), Value::Number(report.literal_skipped as f64));
    counts.insert("scenario_files".into(), Value::Number(report.scenario_files as f64));
    counts.insert("scenario_units".into(), Value::Number(report.scenario_units as f64));
    counts.insert(
        "character_variants".into(),
        Value::Number(report.character_variants as f64),
    );
    counts.insert("characters".into(), Value::Number(report.characters as f64));
    counts.insert(
        "runtime_character_slots".into(),
        Value::Number(report.runtime_character_slots as f64),
    );
    counts.insert(
        "runtime_character_values".into(),
        Value::Number(report.runtime_character_values as f64),
    );
    root.insert("counts".into(), Value::Object(counts));
    root.insert(
        "skipped".into(),
        Value::Array(report.skipped.iter().map(|s| Value::String(s.clone())).collect()),
    );
    root.insert(
        "warnings".into(),
        Value::Array(report.warnings.iter().map(|s| Value::String(s.clone())).collect()),
    );
    let text = json::to_pretty(&Value::Object(root));
    std::fs::write(out.join("manifest.json"), text)
        .map_err(|e| Failure::runtime(format!("failed to write manifest.json: {e}")))
}
pub(crate) use json_file::write_translate_json;
