mod export;
mod extract;
mod runtime;

use std::path::Path;

pub(super) use export::ExportCharacterRequest;
pub(super) use export::export_characters;
pub(super) use extract::extract_choice_rows;
pub(super) use runtime::RuntimeCharacterExport;
pub(super) use runtime::export_runtime_characters;
use yu_engine::Failure;

use crate::export::CHARACTER_HEADER;
use crate::export::ExportReport;
use crate::export::translate::write_csv;

pub(super) fn write_character_outputs(
    out: &Path,
    rows: &[[String; 8]],
    marks: &[[String; 5]],
    report: &mut ExportReport,
    write: bool,
) -> Result<(), Failure> {
    report.characters = rows.len() as u64;
    if rows.is_empty() || !write {
        return Ok(());
    }
    write_csv(&out.join("characters.csv"), &CHARACTER_HEADER, rows)?;
    let mut by_variant: std::collections::BTreeMap<&str, Vec<[String; 8]>> = std::collections::BTreeMap::new();
    for row in rows {
        by_variant.entry(row[0].as_str()).or_default().push(row.clone());
    }
    for (variant, variant_rows) in by_variant {
        write_csv(
            &out.join(format!("characters_{variant}.csv")),
            &CHARACTER_HEADER,
            &variant_rows,
        )?;
    }
    if !marks.is_empty() {
        write_csv(
            &out.join("characters_marks.csv"),
            &["variant", "table", "order", "codec", "mark"],
            marks,
        )?;
    }
    report.characters = rows.len() as u64;
    Ok(())
}

pub(super) fn character_variant(path: &str, fallback: yu_format::Codec) -> (String, yu_format::Codec) {
    let lower = path.to_ascii_lowercase();
    if lower.contains("_cn") || lower.contains("_chs") {
        ("cn".into(), yu_format::Codec::Gbk)
    } else if lower.contains("_tw") || lower.contains("_cht") {
        ("tw".into(), yu_format::Codec::Big5)
    } else {
        ("base".into(), fallback)
    }
}
