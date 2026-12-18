use super::*;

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
            let key = LookupKey::new(&name_bytes, CODEC)
                .map_err(|e| Failure::runtime(format!("invalid script key: {e}")))?;
            let bytes = match source.open(&key) {
                Ok(bytes) => bytes,
                Err(diag) => {
                    report
                        .skipped
                        .push(format!("{rel_path}: read failed {diag}"));
                    continue;
                }
            };
            report.scenario_files += 1;
            let mut file_rows = 0usize;
            let file_lines = extract_scenario_lines(
                &bytes,
                variant_codec,
                file_tunnel,
                &rel_path,
                &mut report.warnings,
            );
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
                let dest = scenario_dir
                    .join(&variant)
                    .join(sanitized_rel_path(&rel_path));
                if let Some(parent) = dest.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| {
                        Failure::runtime(format!("failed to create {}: {e}", parent.display()))
                    })?;
                }
                write_text(&dest, &decoded)?;
            }
        }
    }
    if !rows.is_empty() && format == ExportFormat::Csv {
        write_csv(
            &out.join("scenario.csv"),
            &[
                "variant", "file", "line", "seq", "kind", "macro", "scene", "label", "codec",
                "text",
            ],
            &rows,
        )?;
    }
    Ok(rows)
}
