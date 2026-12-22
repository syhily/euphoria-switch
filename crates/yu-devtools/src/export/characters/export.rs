use std::path::Path;

use yu_engine::Failure;
use yu_engine::project::CODEC;
use yu_format::script::yscm;
use yu_format::script::ystb;
use yu_format::script::ystl;
use yu_vfs::DataSource;
use yu_vfs::LookupKey;

use crate::export::ExportFormat;
use crate::export::ExportReport;
use crate::export::TextProfile;
use crate::export::characters::character_variant;
use crate::export::characters::extract::CharacterExtractQuery;
use crate::export::characters::extract::extract_character_rows;
use crate::export::characters::write_character_outputs;
use crate::export::read_optional;
use crate::export::scenarios::decode_text;
use crate::export::text_quoted_segments;

pub(crate) struct ExportCharacterRequest<'a> {
    pub scripts: &'a [u32],
    pub table: &'a yscm::CommandTable,
    pub key: &'a [u8; 4],
    pub fallback_codec: yu_format::Codec,
    pub tunnel: Option<&'a yu_format::text::TunnelTable>,
    pub format: ExportFormat,
    pub out: &'a Path,
    pub report: &'a mut ExportReport,
    pub profile: Option<&'a TextProfile>,
}

type CharacterRows = (Vec<[String; 8]>, Vec<[String; 5]>);
pub(crate) fn export_characters(
    source: &dyn DataSource,
    params: ExportCharacterRequest<'_>,
) -> Result<CharacterRows, Failure> {
    let ExportCharacterRequest {
        scripts,
        table,
        key,
        fallback_codec,
        tunnel,
        format,
        out,
        report,
        profile,
    } = params;
    let origin = b"yu-cli export characters";
    let Some(profile) = profile else {
        return Ok((Vec::new(), Vec::new()));
    };
    let (Some(name_api), Some(match_arg), Some(name_arg)) =
        (profile.name_api.as_deref(), profile.match_arg, profile.name_arg)
    else {
        report
            .warnings
            .push("text profile lacks name_api or arg_mapping; character table not exported".to_string());
        return Ok((Vec::new(), Vec::new()));
    };
    let mark_api = profile.mark_api.as_deref().unwrap_or("");
    let mut all_rows: Vec<[String; 8]> = Vec::new();
    let mut marks: Vec<[String; 5]> = Vec::new();
    let mut variants: Vec<String> = Vec::new();

    if let Some(path) = profile.char_def.as_deref() {
        let codec = profile.codec.unwrap_or(fallback_codec);
        let encoded = codec.encode_lossy(path);
        if let Ok(key_bytes) = LookupKey::new(&encoded, CODEC)
            && source.exists(&key_bytes)
        {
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
                let plain_tunnel = if codec == yu_format::Codec::Cp932 { tunnel } else { None };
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
                            .map_or_default(|part| decode_text(codec, plain_tunnel, part).0)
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
                report
                    .skipped
                    .push(format!("character table s{}: decrypt failed {e}", entry.index));
                continue;
            }
        };
        let script = match ystb::decode(&segs, entry.index, table, yu_format::Codec::Cp932, origin) {
            Ok(script) => script,
            Err(e) => {
                report
                    .skipped
                    .push(format!("character table s{}: decode failed {e}", entry.index));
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
            CharacterExtractQuery {
                args: &segs.args_data,
                variant: &variant,
                table: &path,
                codec: row_codec,
                tunnel: file_tunnel,
                sid: entry.index,
                name_api,
                mark_api,
                match_arg,
                name_arg,
            },
        );
        if rows.is_empty() {
            continue;
        }
        if !variants.contains(&variant) {
            variants.push(variant);
        }
        all_rows.extend(rows);
        marks.extend(variant_marks);
    }

    if !profile.marks.is_empty() {
        let mark_codec = profile.script_codec.or(profile.codec).unwrap_or(fallback_codec);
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
