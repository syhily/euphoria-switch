mod write;

use std::path::PathBuf;

pub(crate) use write::TranslateJsonRows;
pub(super) use write::write_csv;
pub(super) use write::write_manifest;
pub(super) use write::write_text;
pub(super) use write::write_translate_json;

use crate::export::ExportReport;

pub(super) fn safe_name(path: &str) -> String {
    let mut out = String::new();
    for ch in path.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == '.' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() { "unnamed".into() } else { trimmed }
}

pub(super) fn csv_escape(field: &str) -> String {
    if field.chars().any(|c| c == ',' || c == '"' || c == '\n' || c == '\r') {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

pub fn summary(report: &ExportReport) -> String {
    let codec_label = "fixed cp932";
    let literal_summary = format!("{}(skipped {})", report.literal_units, report.literal_skipped);
    format!(
        "export: scripts={} text={} literals={} scenario={}({} files) characters={}({} variants) codec={}({})",
        report.scripts,
        report.text_units,
        literal_summary,
        report.scenario_units,
        report.scenario_files,
        report.characters,
        report.character_variants,
        "cp932",
        codec_label
    )
}

pub(super) fn sanitized_rel_path(rel: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for part in rel.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." || part.contains(':') {
            out.push("_");
        } else {
            out.push(part);
        }
    }
    if out.as_os_str().is_empty() {
        out.push("_");
    }
    out
}
