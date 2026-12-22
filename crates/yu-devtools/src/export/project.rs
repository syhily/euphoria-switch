use std::path::Path;

use yu_engine::Failure;
use yu_engine::project::Project;
use yu_format::script::yscm;
use yu_format::script::ystb;
use yu_format::script::ystl;

use crate::export::ExportFormat;
use crate::export::ExportOptions;
use crate::export::ExportReport;
use crate::export::characters::ExportCharacterRequest;
use crate::export::characters::RuntimeCharacterExport;
use crate::export::characters::export_characters;
use crate::export::characters::export_runtime_characters;
use crate::export::characters::extract_choice_rows;
use crate::export::collect_scripts;
use crate::export::read_optional;
use crate::export::read_required;
use crate::export::scenarios::decode_text;
use crate::export::scenarios::export_scenarios;
use crate::export::scenarios::group_literal_bytes;
use crate::export::scenarios::output_rel_prefix;
use crate::export::scenarios::text_literal_ok;
use crate::export::scenarios::window_payload;
use crate::export::text_codec::resolve_text_codec;
use crate::export::translate::TranslateJsonRows;
use crate::export::translate::safe_name;
use crate::export::translate::write_csv;
use crate::export::translate::write_manifest;
use crate::export::translate::write_text;
use crate::export::translate::write_translate_json;

pub fn export_project(project: &Project, out: &Path, options: &ExportOptions) -> Result<ExportReport, Failure> {
    std::fs::create_dir_all(out)
        .map_err(|e| Failure::runtime(format!("failed to create the output directory {}: {e}", out.display())))?;

    let source = project.open_source()?;
    let key = project.resolve_script_key(options.script_key)?;
    let origin = b"yu-cli export";

    let ysc = read_required(source.as_ref(), "ysbin/ysc.ybn", origin)?;
    let table =
        yscm::CommandTable::parse(&ysc, origin).map_err(|e| Failure::runtime(format!("ysc.ybn parse failed: {e}")))?;
    let list_bytes = read_required(source.as_ref(), "ysbin/yst_list.ybn", origin)?;
    let list = ystl::ScriptList::parse(&list_bytes, origin)
        .map_err(|e| Failure::runtime(format!("yst_list.ybn parse failed: {e}")))?;

    let scripts = collect_scripts(source.as_ref())?;
    let mut report = ExportReport {
        script_key_hex: key.hex(),
        script_key_source: key.source.describe(),
        ..ExportReport::default()
    };

    let (codec, source_label, scores) =
        resolve_text_codec(source.as_ref(), &scripts, &table, &key.bytes, options, &mut report)?;
    report.text_codec = codec;
    report.text_codec_source = source_label;
    report.text_codec_scores = scores;

    let tunnel = if codec == yu_format::Codec::Cp932 {
        yu_engine::patch::load_tunnel(project)?
    } else {
        None
    };
    report.text_tunnel = tunnel.is_some();
    let tunnel = tunnel.as_ref();

    let mut text_rows: Vec<[String; 7]> = Vec::new();
    let mut literal_rows: Vec<[String; 9]> = Vec::new();
    let mut choice_rows: Vec<[String; 5]> = Vec::new();
    let text_dir = out.join("text");
    if options.format == ExportFormat::Csv {
        std::fs::create_dir_all(&text_dir)
            .map_err(|e| Failure::runtime(format!("failed to create {}: {e}", text_dir.display())))?;
    }

    for sid in &scripts {
        let name = format!("ysbin/yst{sid:05}.ybn");
        let data = match read_optional(source.as_ref(), &name) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => {
                report.skipped.push(format!("s{sid}: {name} missing from the pack"));
                continue;
            }
            Err(e) => {
                report.skipped.push(format!("s{sid}: failed to read {name}: {e}"));
                continue;
            }
        };
        let segs = match ystb::Segments::decrypt(&data, &key.bytes, origin) {
            Ok(segs) => segs,
            Err(e) => {
                report.skipped.push(format!("s{sid}: decrypt failed: {e}"));
                continue;
            }
        };
        let script = match ystb::decode(&segs, *sid, &table, yu_format::Codec::Cp932, origin) {
            Ok(script) => script,
            Err(e) => {
                report.skipped.push(format!("s{sid}: decode failed: {e}"));
                continue;
            }
        };
        let entry = list.entries.iter().find(|e| e.index == *sid);
        let source_path: String =
            entry.map_or_default(|e| yu_format::Codec::Cp932.decode_lossy(&e.name).0.into_iter().collect());
        report.scripts += 1;

        let mut line = 1u32;
        let mut unit = 0u32;
        let mut body = String::new();
        for (pc, group) in script.groups.iter().enumerate() {
            if group.command.as_ref() == "RETURNCODE" {
                line += 1;
            }
            if group.command.as_ref() != "WORD" {
                continue;
            }
            let Some(window) = group.windows.first() else {
                report
                    .warnings
                    .push(format!("s{sid} pc{pc}: WORD missing its argument window; skipped"));
                continue;
            };

            if window
                .bytes
                .get(4..8)
                .and_then(|b| b.try_into().ok())
                .map(u32::from_le_bytes)
                == Some(0)
            {
                continue;
            }
            let Some(payload) = window_payload(&window.bytes, &segs.args_data) else {
                report
                    .warnings
                    .push(format!("s{sid} pc{pc}: WORD payload out of bounds; skipped"));
                continue;
            };
            let (text, invalid) = decode_text(codec, tunnel, payload);
            if invalid > 0 {
                report.warnings.push(format!(
                    "s{sid} pc{pc}: {} bytes failed to decode under {} (exported as U+FFFD)",
                    invalid,
                    codec.as_str()
                ));
            }
            report.text_units += 1;
            text_rows.push([
                sid.to_string(),
                source_path.clone(),
                pc.to_string(),
                unit.to_string(),
                line.to_string(),
                codec.as_str().to_string(),
                text.clone(),
            ]);
            unit += 1;
            body.push_str(&text);
            body.push_str("\r\n");
        }
        if !body.is_empty() && options.format == ExportFormat::Csv {
            let mut file_name = format!("{sid:05}_{}", safe_name(&source_path));
            if !file_name.ends_with(".txt") {
                file_name.push_str(".txt");
            }
            write_text(&text_dir.join(file_name), &body)?;
        }

        if options.format == ExportFormat::TranslateJson {
            for (pc, group) in script.groups.iter().enumerate() {
                let rows = extract_choice_rows(group, pc, &segs.args_data, codec, tunnel, *sid);
                report.choices += rows.len() as u64;
                choice_rows.extend(rows);
            }
        }

        if options.include_literals {
            for (pc, group) in script.groups.iter().enumerate() {
                let context = if group.command.as_ref() == "GOSUB" {
                    group_literal_bytes(group, &segs.args_data, codec).first().map_or_else(
                        || group.command.to_string(),
                        |(_, _, raw)| decode_text(codec, tunnel, raw).0,
                    )
                } else {
                    group.command.to_string()
                };
                for (window, segment, raw) in group_literal_bytes(group, &segs.args_data, codec) {
                    let (text, invalid) = decode_text(codec, tunnel, raw);
                    if !text_literal_ok(&text, invalid) {
                        report.literal_skipped += 1;
                        continue;
                    }
                    report.literal_units += 1;
                    literal_rows.push([
                        sid.to_string(),
                        source_path.clone(),
                        pc.to_string(),
                        group.command.to_string(),
                        window.to_string(),
                        segment.to_string(),
                        codec.as_str().to_string(),
                        text,
                        context.clone(),
                    ]);
                }
            }
        }
    }

    if options.format == ExportFormat::Csv {
        write_csv(
            &out.join("text.csv"),
            &["script_id", "script_path", "pc", "unit", "line", "codec", "text"],
            &text_rows,
        )?;
        if options.include_literals {
            write_csv(
                &out.join("literals.csv"),
                &[
                    "script_id",
                    "script_path",
                    "pc",
                    "command",
                    "window",
                    "segment",
                    "codec",
                    "text",
                    "context",
                ],
                &literal_rows,
            )?;
        }
    }

    let skip_prefix = output_rel_prefix(project, out);
    let scenario_rows = export_scenarios(
        source.as_ref(),
        out,
        codec,
        tunnel,
        skip_prefix.as_deref(),
        options.format,
        &mut report,
    )?;

    let (character_rows, character_marks) = export_characters(
        source.as_ref(),
        ExportCharacterRequest {
            scripts: &scripts,
            table: &table,
            key: &key.bytes,
            fallback_codec: codec,
            tunnel,
            format: options.format,
            out,
            report: &mut report,
            profile: options.text_profile.as_ref(),
        },
    )?;
    if options.runtime_characters
        && options.format == ExportFormat::Csv
        && let Err(e) = export_runtime_characters(
            project,
            &key.bytes,
            RuntimeCharacterExport {
                codec,
                tunnel,
                static_rows: &character_rows,
                ticks: options.runtime_ticks,
                out,
                report: &mut report,
            },
        )
    {
        report.warnings.push(format!(
            "runtime-characters: {e} (the static character table was still exported)"
        ));
    }

    if options.format == ExportFormat::TranslateJson {
        write_translate_json(
            project,
            out,
            TranslateJsonRows {
                codec,
                report: &report,
                text_rows: &text_rows,
                scenario_rows: &scenario_rows,
                character_rows: &character_rows,
                character_marks: &character_marks,
                choice_rows: &choice_rows,
                literal_rows: &literal_rows,
                profile: options.text_profile.as_ref(),
            },
        )?;
        return Ok(report);
    }
    write_manifest(project, out, options, &report)?;
    Ok(report)
}
