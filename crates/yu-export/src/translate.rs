mod write;

use std::path::PathBuf;

pub(crate) use write::TranslateJsonRows;
pub(super) use write::write_csv;
pub(super) use write::write_manifest;
pub(super) use write::write_text;
pub(super) use write::write_translate_json;

use crate::ExportReport;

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
    let codec_label = if report.text_tunnel {
        format!("{}+tunnel", report.text_codec_source)
    } else {
        report.text_codec_source.clone()
    };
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
        report.text_codec.as_str(),
        codec_label
    )
}

pub fn summary_translate(report: &ExportReport) -> String {
    let codec_label = if report.text_tunnel {
        format!("{}+tunnel", report.text_codec_source)
    } else {
        report.text_codec_source.clone()
    };
    format!(
        "export(translate-json): characters={} choices={} literals={} text={}(word {} + scenario {}) codec={}({})",
        report.characters,
        report.choices,
        report.literal_units,
        report.text_units + report.scenario_units,
        report.text_units,
        report.scenario_units,
        report.text_codec.as_str(),
        codec_label
    )
}

pub fn output_layout() -> [&'static str; 6] {
    [
        "manifest.json",
        "text.csv",
        "literals.csv",
        "scenario.csv",
        "characters.csv",
        "text/ + scenario/",
    ]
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
