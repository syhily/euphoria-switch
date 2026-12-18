use super::*;
#[allow(clippy::too_many_arguments)]
pub(crate) fn export_characters(
    source: &dyn DataSource,
    scripts: &[u32],
    table: &yscm::CommandTable,
    key: &[u8; 4],
    fallback_codec: yu_format::Codec,
    tunnel: Option<&yu_format::text::TunnelTable>,
    format: ExportFormat,
    out: &Path,
    report: &mut ExportReport,
    profile: Option<&TextProfile>,
) -> Result<(Vec<[String; 8]>, Vec<[String; 5]>), Failure> {
    let origin = b"yu-cli export characters";
    let Some(profile) = profile else {
        return Ok((Vec::new(), Vec::new()));
    };
    let (Some(name_api), Some(match_arg), Some(name_arg)) = (
        profile.name_api.as_deref(),
        profile.match_arg,
        profile.name_arg,
    ) else {
        report.warnings.push(
            "text profile lacks name_api or arg_mapping; character table not exported".to_string(),
        );
        return Ok((Vec::new(), Vec::new()));
    };
    let mark_api = profile.mark_api.as_deref().unwrap_or("");
    let mut all_rows: Vec<[String; 8]> = Vec::new();
    let mut marks: Vec<[String; 5]> = Vec::new();
    let mut variants: Vec<String> = Vec::new();

    if let Some(path) = profile.char_def.as_deref() {
        let codec = profile.codec.unwrap_or(fallback_codec);
        let encoded = codec.encode_lossy(path, path.as_bytes());
        if let Ok(key_bytes) = LookupKey::new(&encoded, CODEC) {
            if source.exists(&key_bytes) {
                let bytes = source
                    .open(&key_bytes)
                    .map_err(|e| Failure::runtime(format!("failed to read {path}: {e}")))?;
                let mut rows = Vec::new();
                let call_suffix = {
                    let mut parts = name_api.rsplit('.');
                    let last = parts.next().unwrap_or(name_api);
                    parts
                        .next()
                        .map_or_else(|| last.to_string(), |prev| format!("{prev}.{last}"))
                };
                let call_needle = format!("{}(", call_suffix.to_ascii_uppercase());
                let mut row_index = 0usize;
                for raw in bytes.split(|b| *b == b'\n') {
                    let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
                    if raw.is_empty() {
                        continue;
                    }
                    let plain_tunnel = if codec == yu_format::Codec::Cp932 {
                        tunnel
                    } else {
                        None
                    };
                    let (text, _) = decode_text(codec, plain_tunnel, raw);
                    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
                    if trimmed.is_empty()
                        || trimmed.starts_with("//")
                        || trimmed.starts_with("/*")
                        || trimmed.starts_with('*')
                        || trimmed.starts_with('#')
                    {
                        continue;
                    }
                    let is_call = text.to_ascii_uppercase().contains(&call_needle);
                    if !is_call
                        && (trimmed.starts_with('\\')
                            || trimmed.starts_with('@')
                            || trimmed.contains('[')
                            || trimmed.contains(']'))
                    {
                        continue;
                    }
                    let (display, name) = if is_call {
                        let args = text_quoted_segments(raw);
                        let decode = |index: usize| {
                            args.get(index)
                                .map(|part| decode_text(codec, plain_tunnel, part).0)
                                .unwrap_or_default()
                        };
                        (decode(match_arg), decode(name_arg))
                    } else {
                        (text.clone(), text)
                    };
                    if display.is_empty() {
                        continue;
                    }
                    rows.push([
                        "base".to_string(),
                        path.to_string(),
                        row_index.to_string(),
                        display,
                        name,
                        "-1".into(),
                        "-".into(),
                        codec.as_str().to_string(),
                    ]);
                    row_index += 1;
                }
                if !rows.is_empty() {
                    variants.push("base".to_string());
                    all_rows.extend(rows);
                }
            }
        }
    }

    let Some(list_bytes) = read_optional(source, "ysbin/yst_list.ybn")? else {
        write_character_outputs(out, &all_rows, &marks, report, format == ExportFormat::Csv)?;
        return Ok((all_rows, marks));
    };
    let list = ystl::ScriptList::parse(&list_bytes, origin)
        .map_err(|e| Failure::runtime(format!("yst_list.ybn parse failed: {e}")))?;
    for entry in &list.entries {
        let path: String = yu_format::Codec::Cp932
            .decode_lossy(&entry.name)
            .0
            .into_iter()
            .collect();
        if !scripts.contains(&entry.index) {
            continue;
        }
        let (variant, variant_codec) = character_variant(&path, fallback_codec);
        let row_codec = if variant == "base" {
            profile.script_codec.unwrap_or(variant_codec)
        } else {
            variant_codec
        };
        let name = format!("ysbin/yst{:05}.ybn", entry.index);
        let Some(data) = read_optional(source, &name)? else {
            report.skipped.push(format!(
                "character table s{}: {name} missing from the pack",
                entry.index
            ));
            continue;
        };
        let segs = match ystb::Segments::decrypt(&data, key, origin) {
            Ok(segs) => segs,
            Err(e) => {
                report.skipped.push(format!(
                    "character table s{}: decrypt failed {e}",
                    entry.index
                ));
                continue;
            }
        };
        let script = match ystb::decode(&segs, entry.index, table, yu_format::Codec::Cp932, origin)
        {
            Ok(script) => script,
            Err(e) => {
                report.skipped.push(format!(
                    "character table s{}: decode failed {e}",
                    entry.index
                ));
                continue;
            }
        };
        let file_tunnel = if row_codec == yu_format::Codec::Cp932 {
            tunnel
        } else {
            None
        };
        let (rows, variant_marks) = extract_character_rows(
            &script,
            &segs.args_data,
            &variant,
            &path,
            row_codec,
            file_tunnel,
            entry.index,
            name_api,
            mark_api,
            match_arg,
            name_arg,
        );
        if rows.is_empty() {
            continue;
        }
        if !variants.contains(&variant) {
            variants.push(variant.clone());
        }
        all_rows.extend(rows);
        marks.extend(variant_marks);
    }

    if !profile.marks.is_empty() {
        let mark_codec = profile
            .script_codec
            .or(profile.codec)
            .unwrap_or(fallback_codec);
        marks = profile
            .marks
            .iter()
            .enumerate()
            .map(|(index, mark)| {
                [
                    "base".to_string(),
                    profile.char_def.clone().unwrap_or_default(),
                    index.to_string(),
                    mark_codec.as_str().to_string(),
                    mark.clone(),
                ]
            })
            .collect();
    }

    if all_rows.is_empty() {
        report.warnings.push(format!(
            "no character table found (profile name_api `{name_api}`); normal if this title has none"
        ));
    }
    write_character_outputs(out, &all_rows, &marks, report, format == ExportFormat::Csv)?;
    report.character_variants = variants.len() as u32;
    Ok((all_rows, marks))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn export_runtime_characters(
    project: &Project,
    key: &[u8; 4],
    codec: yu_format::Codec,
    tunnel: Option<&yu_format::text::TunnelTable>,
    static_rows: &[[String; 8]],
    ticks: u32,
    out: &Path,
    report: &mut ExportReport,
) -> Result<(), Failure> {
    use yu_rt::input::InputTimeline;
    use yu_rt::value::Value;
    use yu_rt::{BootConfig, Vm};

    let names: std::collections::BTreeSet<&str> = static_rows
        .iter()
        .flat_map(|row| [row[3].as_str(), row[4].as_str()])
        .filter(|name| !name.is_empty())
        .collect();
    if names.is_empty() {
        report.warnings.push(
            "runtime-characters: the static character table is empty; skipping runtime matching"
                .into(),
        );
        return Ok(());
    }

    let source = project.open_source()?;
    let aux = project.open_aux()?;
    let mut vm = Vm::boot_with_aux(
        source,
        Some(aux),
        BootConfig {
            entry_label: "SYSTEM_START".into(),
            script_key: *key,
            codecs: yu_rt::CodecConfig {
                script: codec,
                text: codec,
                name: yu_format::Codec::Cp932,
            },
            ..BootConfig::default()
        },
    )
    .map_err(|e| Failure::runtime(format!("boot failed: {e}")))?;
    for frame in 0..ticks.max(1) {
        let _ = vm.tick_at(frame, &InputTimeline::new());
    }

    let mut rows: Vec<[String; 4]> = Vec::new();
    let mut slots = 0u32;
    for (var, slot) in vm.store().iter() {
        let slot_values = slot.to_values();
        let mut values = Vec::with_capacity(slot_values.len());
        for value in &slot_values {
            let Value::Str(bytes) = value else {
                values.push(String::new());
                continue;
            };
            values.push(decode_text(codec, tunnel, bytes).0);
        }
        let matched: Vec<(usize, &String)> = values
            .iter()
            .enumerate()
            .filter(|(_, text)| !text.is_empty() && names.contains(text.as_str()))
            .collect();
        if matched.len() < 2 {
            continue;
        }
        slots += 1;
        for (index, text) in matched {
            rows.push([
                var.id.to_string(),
                index.to_string(),
                text.clone(),
                var.display(),
            ]);
        }
    }
    if rows.is_empty() {
        report.warnings.push(format!(
            "runtime-characters: no matching array after {ticks} boot ticks (the defining script may not run, or names are assembled dynamically)"
        ));
        return Ok(());
    }
    write_csv(
        &out.join("characters_runtime.csv"),
        &["slot", "index", "value", "var"],
        &rows,
    )?;
    report.runtime_character_slots = slots;
    report.runtime_character_values = rows.len() as u64;
    Ok(())
}
