mod extract;
mod lines;
mod literals;

use std::path::Path;

pub use extract::extract_macros;
pub(super) use extract::extract_scenario_lines;
pub use lines::clean_line;
pub use lines::split_leading_command;
pub(super) use literals::decode_text;
pub use literals::group_arg_literals;
pub(super) use literals::group_literal_bytes;
pub(super) use literals::group_literals;
pub(super) use literals::looks_binary;
pub use literals::quoted_segments;
pub(super) use literals::scenario_text_samples;
pub(super) use literals::text_literal_ok;
pub use literals::text_quoted_segments;
pub(super) use literals::window_payload;
use yu_vfs::DataSource;
use yu_vfs::EntryKind;
use yu_vfs::LookupKey;

use crate::Failure;
use crate::export::ExportFormat;
use crate::export::ExportReport;
use crate::export::is_scenario_dir;
use crate::export::translate::sanitized_rel_path;
use crate::export::translate::write_csv;
use crate::export::translate::write_text;
use crate::project::CODEC;
use crate::project::Project;

pub(super) fn scenario_variant(dir: &str, fallback: yu_format::Codec) -> (String, yu_format::Codec) {
    let leaf = dir.rsplit('/').next().unwrap_or(dir);
    let lower = leaf.to_ascii_lowercase();
    if lower == "scenario" {
        ("base".into(), fallback)
    } else if lower.contains("cn") || lower.contains("chs") {
        ("cn".into(), yu_format::Codec::Gbk)
    } else if lower.contains("tw") || lower.contains("cht") {
        ("tw".into(), yu_format::Codec::Big5)
    } else {
        let variant = lower.trim_end_matches("_scenario").to_string();
        (variant, fallback)
    }
}

pub(super) fn output_rel_prefix(project: &Project, out: &Path) -> Option<Vec<u8>> {
    let out_abs = std::fs::canonicalize(out).ok()?;
    for base in [project.data_root(), project.root()] {
        let Ok(base_abs) = std::fs::canonicalize(base) else {
            continue;
        };
        if let Ok(rel) = out_abs.strip_prefix(&base_abs) {
            let text = rel.to_string_lossy().replace('\\', "/");
            if !text.is_empty() {
                return Some(text.into_bytes());
            }
        }
    }
    None
}

pub(crate) fn find_scenario_dirs(
    source: &dyn DataSource,
    dir_bytes: &[u8],
    display: &str,
    depth: usize,
    skip_prefix: Option<&[u8]>,
    out: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), Failure> {
    if depth > 3 {
        return Ok(());
    }
    let key = if dir_bytes.is_empty() {
        LookupKey::root()
    } else {
        LookupKey::new(dir_bytes, CODEC).map_err(|e| Failure::runtime(format!("invalid directory key: {e}")))?
    };
    let entries = match source.list(&key) {
        Ok(entries) => entries,
        Err(diag) if diag.is_missing() => return Ok(()),
        Err(diag) => return Err(Failure::runtime(format!("failed to list {display}: {diag}"))),
    };
    for entry in entries {
        if !matches!(entry.kind, EntryKind::Dir) {
            continue;
        }
        let name = display_name(&entry.name);
        let mut child = dir_bytes.to_vec();
        if !child.is_empty() {
            child.push(b'/');
        }
        child.extend_from_slice(&entry.name);
        let child_display = if display.is_empty() {
            name.clone()
        } else {
            format!("{display}/{name}")
        };
        if let Some(skip) = skip_prefix {
            let inside = child.starts_with(skip) && (child.len() == skip.len() || child.get(skip.len()) == Some(&b'/'));
            if inside {
                continue;
            }
        }

        let mut marker = child.clone();
        marker.extend_from_slice(b"/manifest.json");
        if LookupKey::new(&marker, CODEC)
            .map(|key| source.exists(&key))
            .unwrap_or(false)
        {
            continue;
        }
        if is_scenario_dir(&name) {
            out.push((child_display, child));
        } else {
            find_scenario_dirs(source, &child, &child_display, depth + 1, skip_prefix, out)?;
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
) -> Result<(), Failure> {
    if depth > 3 {
        return Ok(());
    }
    let key = LookupKey::new(dir_bytes, CODEC).map_err(|e| Failure::runtime(format!("invalid directory key: {e}")))?;
    let entries = match source.list(&key) {
        Ok(entries) => entries,
        Err(diag) if diag.is_missing() => return Ok(()),
        Err(diag) => return Err(Failure::runtime(format!("failed to list {dir_display}: {diag}"))),
    };
    for entry in entries {
        let mut child = dir_bytes.to_vec();
        child.push(b'/');
        child.extend_from_slice(&entry.name);
        let child_display = format!("{dir_display}/{}", display_name(&entry.name));
        match entry.kind {
            EntryKind::Dir => walk_files(source, &child, &child_display, depth + 1, out)?,
            EntryKind::File => {
                let lower = child_display.to_ascii_lowercase();
                if lower.ends_with(".txt") {
                    out.push((child_display, child));
                }
            }
        }
    }
    Ok(())
}

pub(super) fn display_name(bytes: &[u8]) -> String {
    yu_format::Codec::Cp932.decode_lossy(bytes).0.into_iter().collect()
}

pub(crate) fn export_scenarios(
    source: &dyn DataSource,
    out: &Path,
    fallback_codec: yu_format::Codec,
    tunnel: Option<&yu_format::text::TunnelTable>,
    skip_prefix: Option<&[u8]>,
    format: ExportFormat,
    report: &mut ExportReport,
) -> Result<Vec<[String; 10]>, Failure> {
    let mut scenario_dirs: Vec<(String, Vec<u8>)> = Vec::new();
    find_scenario_dirs(source, &[], "", 0, skip_prefix, &mut scenario_dirs)?;
    let mut rows: Vec<[String; 10]> = Vec::new();
    let scenario_dir = out.join("scenario");
    for (dir_name, dir_bytes) in scenario_dirs {
        let (variant, variant_codec) = scenario_variant(&dir_name, fallback_codec);

        let file_tunnel = if variant_codec == yu_format::Codec::Cp932 {
            tunnel
        } else {
            None
        };
        let mut files = Vec::new();
        walk_files(source, &dir_bytes, &dir_name, 0, &mut files)?;
        for (rel_path, name_bytes) in files {
            let key =
                LookupKey::new(&name_bytes, CODEC).map_err(|e| Failure::runtime(format!("invalid script key: {e}")))?;
            let bytes = match source.open(&key) {
                Ok(bytes) => bytes,
                Err(diag) => {
                    report.skipped.push(format!("{rel_path}: read failed {diag}"));
                    continue;
                }
            };
            report.scenario_files += 1;
            let mut file_rows = 0usize;
            let file_lines =
                extract_scenario_lines(&bytes, variant_codec, file_tunnel, &rel_path, &mut report.warnings);
            let mut decoded = String::new();
            for (line_no, seq, scene, label, kind, macro_name, text) in &file_lines {
                rows.push([
                    variant.clone(),
                    rel_path.clone(),
                    line_no.to_string(),
                    seq.to_string(),
                    kind.clone(),
                    macro_name.clone(),
                    scene.clone(),
                    label.clone(),
                    variant_codec.as_str().to_string(),
                    text.clone(),
                ]);
                report.scenario_units += 1;
                file_rows += 1;
            }
            if file_rows > 0 && format == ExportFormat::Csv {
                let (file_text, invalid) = decode_text(variant_codec, file_tunnel, &bytes);

                if invalid > 0 {
                    report.warnings.push(format!(
                        "{rel_path}: {} bytes failed to decode under {} (the human-readable copy contains U+FFFD; the CSV keeps dialogue lines only)",
                        invalid,
                        variant_codec.as_str()
                    ));
                }
                decoded.push_str(&file_text);
                let dest = scenario_dir.join(&variant).join(sanitized_rel_path(&rel_path));
                if let Some(parent) = dest.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| Failure::runtime(format!("failed to create {}: {e}", parent.display())))?;
                }
                write_text(&dest, &decoded)?;
            }
        }
    }
    if !rows.is_empty() && format == ExportFormat::Csv {
        write_csv(
            &out.join("scenario.csv"),
            &[
                "variant", "file", "line", "seq", "kind", "macro", "scene", "label", "codec", "text",
            ],
            &rows,
        )?;
    }
    Ok(rows)
}
