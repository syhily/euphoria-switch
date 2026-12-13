use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use yu_format::codec::auto;
use yu_format::{yscm, ystb, ystl};
use yu_vfs::{DataSource, EntryKind, LookupKey};

use crate::json::{self, Value};
use crate::project::{Project, CODEC};
use crate::Failure;

const BOM: &[u8] = &[0xef, 0xbb, 0xbf];

const AUTO_SAMPLE_BYTES: usize = 64 * 1024;

const AUTO_SAMPLE_SCRIPTS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextCodecChoice {
    Auto,

    Fixed(yu_format::Codec),
}

impl TextCodecChoice {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "cp932" | "sjis" | "shift_jis" | "" => Ok(Self::Fixed(yu_format::Codec::Cp932)),
            "gbk" | "cp936" => Ok(Self::Fixed(yu_format::Codec::Gbk)),
            "big5" | "cp950" => Ok(Self::Fixed(yu_format::Codec::Big5)),
            "cp949" | "uhc" | "euc-kr" | "euckr" | "kr" => Ok(Self::Fixed(yu_format::Codec::Cp949)),
            "cp1252" | "windows-1252" | "win1252" => Ok(Self::Fixed(yu_format::Codec::Cp1252)),
            "utf8" | "utf-8" => Ok(Self::Fixed(yu_format::Codec::Utf8)),
            other => Err(format!(
                "text-codec accepts only auto|cp932|gbk|big5|cp949|cp1252|utf8, got `{other}`"
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExportFormat {
    #[default]
    Csv,

    TranslateJson,
}

impl ExportFormat {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "csv" | "" => Ok(Self::Csv),
            "translate-json" | "translate" | "json" => Ok(Self::TranslateJson),
            other => Err(format!(
                "format accepts only csv|translate-json, got `{other}`"
            )),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct TextProfile {
    pub adapter: Option<String>,
    pub codec: Option<yu_format::Codec>,
    pub script_codec: Option<yu_format::Codec>,
    pub char_def: Option<String>,
    pub text_define: Option<String>,
    pub name_api: Option<String>,
    pub mark_api: Option<String>,
    pub match_arg: Option<usize>,
    pub name_arg: Option<usize>,
    pub marks: Vec<String>,
    pub ruby: Option<RubyMarkers>,
    pub two_part_separator: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RubyMarkers {
    pub open: String,
    pub mid: String,
    pub close: String,
}

fn parse_profile_codec(value: &str) -> Option<yu_format::Codec> {
    match value.trim().to_ascii_lowercase().as_str() {
        "cp932" => Some(yu_format::Codec::Cp932),
        "gbk" => Some(yu_format::Codec::Gbk),
        "big5" => Some(yu_format::Codec::Big5),
        "cp949" => Some(yu_format::Codec::Cp949),
        "cp1252" => Some(yu_format::Codec::Cp1252),
        "utf8" | "utf-8" => Some(yu_format::Codec::Utf8),
        _ => None,
    }
}

impl TextProfile {
    pub fn from_json(value: &Value) -> Result<Self, Failure> {
        let object = value
            .as_object()
            .ok_or_else(|| Failure::runtime("text profile root must be an object".to_string()))?;
        let text = |key: &str| {
            object
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        };
        let marks = object
            .get("marks")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|mark| !mark.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let ruby = object
            .get("ruby")
            .and_then(Value::as_object)
            .and_then(|ruby| {
                let open = ruby.get("open").and_then(Value::as_str)?.to_string();
                let mid = ruby.get("mid").and_then(Value::as_str)?.to_string();
                let close = ruby.get("close").and_then(Value::as_str)?.to_string();
                if open.is_empty() || mid.is_empty() || close.is_empty() {
                    None
                } else {
                    Some(RubyMarkers { open, mid, close })
                }
            });
        let two_part_separator = object
            .get("two_part")
            .and_then(|two| {
                two.as_str().map(str::to_string).or_else(|| {
                    two.as_object()
                        .and_then(|two| two.get("separator"))
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
            })
            .or_else(|| text("two_part_separator"))
            .filter(|separator| !separator.is_empty());
        let arg_mapping = object.get("arg_mapping").and_then(Value::as_object);
        let arg_index = |key: &str| {
            arg_mapping
                .and_then(|mapping| mapping.get(key))
                .and_then(Value::as_u64)
                .and_then(|value| usize::try_from(value).ok())
        };
        let parse_codec = |key: &str| -> Result<Option<yu_format::Codec>, Failure> {
            match object.get(key).and_then(Value::as_str) {
                Some(value) if !value.trim().is_empty() => {
                    Ok(Some(parse_profile_codec(value).ok_or_else(|| {
                        Failure::runtime(format!("unsupported text profile {key}: `{value}`"))
                    })?))
                }
                _ => Ok(None),
            }
        };
        let codec = parse_codec("codec")?;
        let script_codec = parse_codec("script_codec")?;
        Ok(Self {
            adapter: text("adapter"),
            codec,
            script_codec,
            char_def: text("char_def"),
            text_define: text("text_define"),
            name_api: text("name_api"),
            mark_api: text("mark_api"),
            match_arg: arg_index("match"),
            name_arg: arg_index("name"),
            marks,
            ruby,
            two_part_separator,
        })
    }
}

#[derive(Clone, Debug)]
pub struct ExportOptions {
    pub text_codec: TextCodecChoice,

    pub script_key: Option<[u8; 4]>,

    pub include_literals: bool,

    pub format: ExportFormat,

    pub runtime_characters: bool,

    pub runtime_ticks: u32,

    pub text_profile: Option<TextProfile>,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            text_codec: TextCodecChoice::Auto,
            script_key: None,
            include_literals: true,
            format: ExportFormat::Csv,
            runtime_characters: false,
            runtime_ticks: 600,
            text_profile: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ExportReport {
    pub text_codec: yu_format::Codec,
    pub text_codec_source: String,
    pub text_codec_scores: Option<(f64, f64)>,

    pub text_tunnel: bool,
    pub script_key_hex: String,
    pub script_key_source: String,
    pub scripts: u32,
    pub text_units: u64,
    pub literal_units: u64,
    pub literal_skipped: u64,
    pub scenario_files: u32,
    pub scenario_units: u64,
    pub character_variants: u32,
    pub characters: u64,

    pub choices: u64,

    pub runtime_character_slots: u32,
    pub runtime_character_values: u64,
    pub skipped: Vec<String>,
    pub warnings: Vec<String>,
}

impl Default for ExportReport {
    fn default() -> Self {
        Self {
            text_codec: yu_format::Codec::Cp932,
            text_codec_source: String::new(),
            text_codec_scores: None,
            text_tunnel: false,
            script_key_hex: String::new(),
            script_key_source: String::new(),
            scripts: 0,
            text_units: 0,
            literal_units: 0,
            literal_skipped: 0,
            scenario_files: 0,
            scenario_units: 0,
            character_variants: 0,
            characters: 0,
            choices: 0,
            runtime_character_slots: 0,
            runtime_character_values: 0,
            skipped: Vec::new(),
            warnings: Vec::new(),
        }
    }
}

pub fn export_project(
    project: &Project,
    out: &Path,
    options: &ExportOptions,
) -> Result<ExportReport, Failure> {
    std::fs::create_dir_all(out).map_err(|e| {
        Failure::runtime(format!(
            "failed to create the output directory {}: {e}",
            out.display()
        ))
    })?;

    let source = project.open_source()?;
    let key = project.resolve_script_key(options.script_key)?;
    let origin = b"yu-cli export";

    let ysc = read_required(source.as_ref(), "ysbin/ysc.ybn", origin)?;
    let table = yscm::CommandTable::parse(&ysc, origin)
        .map_err(|e| Failure::runtime(format!("ysc.ybn parse failed: {e}")))?;
    let list_bytes = read_required(source.as_ref(), "ysbin/yst_list.ybn", origin)?;
    let list = ystl::ScriptList::parse(&list_bytes, origin)
        .map_err(|e| Failure::runtime(format!("yst_list.ybn parse failed: {e}")))?;

    let scripts = collect_scripts(source.as_ref())?;
    let mut report = ExportReport {
        script_key_hex: key.hex(),
        script_key_source: key.source.describe(),
        ..ExportReport::default()
    };

    let (codec, source_label, scores) = resolve_text_codec(
        source.as_ref(),
        &scripts,
        &table,
        &key.bytes,
        options,
        &mut report,
    )?;
    report.text_codec = codec;
    report.text_codec_source = source_label;
    report.text_codec_scores = scores;

    let tunnel = if codec == yu_format::Codec::Cp932 {
        crate::patch::load_tunnel(project)?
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
        std::fs::create_dir_all(&text_dir).map_err(|e| {
            Failure::runtime(format!("failed to create {}: {e}", text_dir.display()))
        })?;
    }

    for sid in &scripts {
        let name = format!("ysbin/yst{sid:05}.ybn");
        let data = match read_optional(source.as_ref(), &name) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => {
                report
                    .skipped
                    .push(format!("s{sid}: {name} missing from the pack"));
                continue;
            }
            Err(e) => {
                report
                    .skipped
                    .push(format!("s{sid}: failed to read {name}: {e}"));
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
        let source_path: String = entry
            .map(|e| {
                yu_format::Codec::Cp932
                    .decode_lossy(&e.name)
                    .0
                    .into_iter()
                    .collect()
            })
            .unwrap_or_default();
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
                report.warnings.push(format!(
                    "s{sid} pc{pc}: WORD missing its argument window; skipped"
                ));
                continue;
            };

            if u32::from_le_bytes(window.bytes[4..8].try_into().unwrap()) == 0 {
                continue;
            }
            let Some(payload) = window_payload(&window.bytes, &segs.args_data) else {
                report.warnings.push(format!(
                    "s{sid} pc{pc}: WORD payload out of bounds; skipped"
                ));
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
                    group_literal_bytes(group, &segs.args_data, codec)
                        .first()
                        .map(|(_, _, raw)| decode_text(codec, tunnel, raw).0)
                        .unwrap_or_else(|| group.command.to_string())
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
            &[
                "script_id",
                "script_path",
                "pc",
                "unit",
                "line",
                "codec",
                "text",
            ],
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
        &scripts,
        &table,
        &key.bytes,
        codec,
        tunnel,
        options.format,
        out,
        &mut report,
        options.text_profile.as_ref(),
    )?;
    if options.runtime_characters && options.format == ExportFormat::Csv {
        if let Err(e) = export_runtime_characters(
            project,
            &key.bytes,
            codec,
            tunnel,
            &character_rows,
            options.runtime_ticks,
            out,
            &mut report,
        ) {
            report.warnings.push(format!(
                "runtime-characters: {e} (the static character table was still exported)"
            ));
        }
    }

    if options.format == ExportFormat::TranslateJson {
        write_translate_json(
            project,
            out,
            codec,
            &report,
            &text_rows,
            &scenario_rows,
            &character_rows,
            &character_marks,
            &choice_rows,
            &literal_rows,
            options.text_profile.as_ref(),
        )?;
        return Ok(report);
    }
    write_manifest(project, out, options, &report)?;
    Ok(report)
}

fn read_required(source: &dyn DataSource, path: &str, _origin: &[u8]) -> Result<Vec<u8>, Failure> {
    let key = LookupKey::new(path.as_bytes(), CODEC)
        .map_err(|e| Failure::runtime(format!("lookup key {path} is invalid: {e}")))?;
    source
        .open(&key)
        .map_err(|e| Failure::missing(format!("the data source lacks {path}: {e}")))
}

fn read_optional(source: &dyn DataSource, path: &str) -> Result<Option<Vec<u8>>, Failure> {
    let key = LookupKey::new(path.as_bytes(), CODEC)
        .map_err(|e| Failure::runtime(format!("lookup key {path} is invalid: {e}")))?;
    match source.open(&key) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(diag) if diag.is_missing() => Ok(None),
        Err(diag) => Err(Failure::runtime(format!("failed to read {path}: {diag}"))),
    }
}

fn collect_scripts(source: &dyn DataSource) -> Result<Vec<u32>, Failure> {
    let key = LookupKey::new(b"ysbin", CODEC)
        .map_err(|e| Failure::runtime(format!("invalid ysbin lookup key: {e}")))?;
    let entries = source
        .list(&key)
        .map_err(|e| Failure::runtime(format!("failed to list ysbin: {e}")))?;
    let mut ids = Vec::new();
    for entry in entries {
        if !matches!(entry.kind, EntryKind::File) {
            continue;
        }
        let name = yu_format::Codec::Cp932.decode_lossy(&entry.name).0;
        let name: String = name.into_iter().collect();
        let Some(digits) = name
            .strip_prefix("yst")
            .and_then(|rest| rest.strip_suffix(".ybn"))
        else {
            continue;
        };
        if digits.len() == 5 && digits.bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(id) = digits.parse::<u32>() {
                ids.push(id);
            }
        }
    }
    ids.sort_unstable();
    ids.dedup();
    Ok(ids)
}

type TextCodecDecision = (yu_format::Codec, String, Option<(f64, f64)>);

fn resolve_text_codec(
    source: &dyn DataSource,
    scripts: &[u32],
    table: &yscm::CommandTable,
    key: &[u8; 4],
    options: &ExportOptions,
    report: &mut ExportReport,
) -> Result<TextCodecDecision, Failure> {
    if let TextCodecChoice::Fixed(codec) = options.text_codec {
        return Ok((codec, "cli".into(), None));
    }
    if let Some(codec) = options
        .text_profile
        .as_ref()
        .and_then(|profile| profile.codec)
    {
        return Ok((codec, "profile".into(), None));
    }
    let origin = b"yu-cli export codec";
    let mut samples: Vec<Vec<u8>> = Vec::new();
    let mut bytes = 0usize;

    for sid in scripts.iter().take(AUTO_SAMPLE_SCRIPTS) {
        let name = format!("ysbin/yst{sid:05}.ybn");
        let Ok(Some(data)) = read_optional(source, &name) else {
            continue;
        };
        let Ok(segs) = ystb::Segments::decrypt(&data, key, origin) else {
            continue;
        };
        let Ok(script) = ystb::decode(&segs, *sid, table, yu_format::Codec::Cp932, origin) else {
            continue;
        };
        for group in &script.groups {
            if group.command.as_ref() != "WORD" {
                continue;
            }
            let Some(payload) = word_payload(group, &segs.args_data) else {
                continue;
            };
            if !is_text_sample(payload) {
                continue;
            }
            samples.push(payload.to_vec());
            bytes += payload.len();
            if bytes >= AUTO_SAMPLE_BYTES {
                break;
            }
        }
        if bytes >= AUTO_SAMPLE_BYTES {
            break;
        }
    }

    if !samples_have_text(&samples) {
        for sample in scenario_text_samples(source)? {
            bytes += sample.len();
            samples.push(sample);
            if bytes >= AUTO_SAMPLE_BYTES {
                break;
            }
        }
    }

    if !samples_have_text(&samples) {
        'scripts: for sid in scripts.iter().take(128) {
            let name = format!("ysbin/yst{sid:05}.ybn");
            let Ok(Some(data)) = read_optional(source, &name) else {
                continue;
            };
            let Ok(segs) = ystb::Segments::decrypt(&data, key, origin) else {
                continue;
            };
            let Ok(script) = ystb::decode(&segs, *sid, table, yu_format::Codec::Cp932, origin)
            else {
                continue;
            };
            for group in &script.groups {
                for (_, _, literal) in
                    group_literal_bytes(group, &segs.args_data, yu_format::Codec::Cp932)
                {
                    if looks_binary(literal) || !is_text_sample(literal) {
                        continue;
                    }
                    samples.push(literal.to_vec());
                    bytes += literal.len();
                    if bytes >= AUTO_SAMPLE_BYTES {
                        break 'scripts;
                    }
                }
            }
        }
    }

    if samples.is_empty() {
        report
            .warnings
            .push("codec.auto.no_samples: no usable text samples; falling back to CP932".into());
        return Ok((yu_format::Codec::Cp932, "default".into(), None));
    }
    let refs: Vec<&[u8]> = samples.iter().map(Vec::as_slice).collect();
    let detection = auto::detect(&refs);
    let mut codec = detection.codec;

    let kana_ratio = detection.cp932.kana as f64 / detection.cp932.total_bytes.max(1) as f64;
    if codec != yu_format::Codec::Cp932 && codec != yu_format::Codec::Utf8 && kana_ratio >= 0.10 {
        codec = yu_format::Codec::Cp932;
    }
    Ok((
        codec,
        "auto".into(),
        Some((detection.cp932.points, detection.gbk.points)),
    ))
}

fn is_text_sample(bytes: &[u8]) -> bool {
    let high = bytes.iter().filter(|b| **b >= 0x80).count();
    high >= 4 && high * 100 >= bytes.len() * 30
}

fn samples_have_text(samples: &[Vec<u8>]) -> bool {
    samples
        .iter()
        .any(|sample| sample.iter().any(|b| *b >= 0x80))
}

fn trim_ascii(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|b| !b.is_ascii_whitespace())
        .map(|i| i + 1)
        .unwrap_or(start);
    &bytes[start..end]
}

fn scenario_text_samples(source: &dyn DataSource) -> Result<Vec<Vec<u8>>, Failure> {
    let mut dirs = Vec::new();
    find_scenario_dirs(source, &[], "", 0, None, &mut dirs)?;
    let mut out = Vec::new();
    let mut bytes = 0usize;
    let mut files_seen = 0usize;
    for (display, dir_bytes) in dirs {
        if scenario_variant(&display, yu_format::Codec::Cp932).0 != "base" {
            continue;
        }
        let mut files = Vec::new();
        walk_files(source, &dir_bytes, &display, 0, &mut files)?;
        for (_, name_bytes) in files {
            if files_seen >= 16 {
                return Ok(out);
            }
            files_seen += 1;
            let Ok(key) = LookupKey::new(&name_bytes, CODEC) else {
                continue;
            };
            let Ok(data) = source.open(&key) else {
                continue;
            };
            for raw in data.split(|b| *b == b'\n') {
                let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
                let trimmed = trim_ascii(raw);
                if trimmed.is_empty()
                    || trimmed[0] == b'#'
                    || trimmed.starts_with(b"//")
                    || trimmed.starts_with(b"/*")
                    || trimmed.starts_with(b"*/")
                {
                    continue;
                }
                let text = if trimmed[0] == 0x5c {
                    let Some(close) = trimmed.iter().rposition(|b| *b == b')') else {
                        continue;
                    };
                    trim_ascii(&trimmed[close + 1..])
                } else {
                    trimmed
                };
                if is_text_sample(text) {
                    out.push(text.to_vec());
                    bytes += text.len();
                    if bytes >= AUTO_SAMPLE_BYTES {
                        return Ok(out);
                    }
                }
            }
        }
    }
    Ok(out)
}

fn word_payload<'a>(group: &yu_format::Group, args: &'a [u8]) -> Option<&'a [u8]> {
    let window = group.windows.first()?;
    window_payload(&window.bytes, args)
}

fn window_payload<'a>(window: &[u8; 12], args: &'a [u8]) -> Option<&'a [u8]> {
    let len = u32::from_le_bytes(window[4..8].try_into().ok()?) as usize;
    let off = u32::from_le_bytes(window[8..12].try_into().ok()?) as usize;
    if len == 0 {
        return None;
    }
    args.get(off..off.checked_add(len)?)
}

fn group_literal_bytes<'a>(
    group: &yu_format::Group,
    args: &'a [u8],
    codec: yu_format::Codec,
) -> Vec<(usize, usize, &'a [u8])> {
    let mut out = Vec::new();
    for (window_index, window) in group.windows.iter().enumerate() {
        let Some(payload) = window_payload(&window.bytes, args) else {
            continue;
        };
        if payload.first() != Some(&b'M') {
            continue;
        }
        for (segment, bytes) in quoted_segments(codec, payload).into_iter().enumerate() {
            out.push((window_index, segment, bytes));
        }
    }
    out
}

fn quoted_segments<'a>(codec: yu_format::Codec, payload: &'a [u8]) -> Vec<&'a [u8]> {
    yu_format::literal::segments(payload, codec)
        .into_iter()
        .map(|(_, bytes)| bytes)
        .collect()
}

fn text_quoted_segments(bytes: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let quote = bytes[i];
        if matches!(quote, b'"' | b'\'' | b'`') {
            let start = i + 1;
            i += 1;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            out.push(&bytes[start..i]);
        }
        i += 1;
    }
    out
}

fn group_literals(
    group: &yu_format::Group,
    args: &[u8],
    codec: yu_format::Codec,
    tunnel: Option<&yu_format::text::TunnelTable>,
) -> Vec<String> {
    group_literal_bytes(group, args, codec)
        .into_iter()
        .map(|(_, _, raw)| decode_text(codec, tunnel, raw).0)
        .collect()
}

fn group_arg_literals(
    group: &yu_format::Group,
    args: &[u8],
    codec: yu_format::Codec,
    tunnel: Option<&yu_format::text::TunnelTable>,
) -> Vec<Option<String>> {
    let mut out = Vec::new();
    for window in group.windows.iter().skip(1) {
        if window.bytes[4..8] == [0, 0, 0, 0] {
            continue;
        }
        let literal = window_payload(&window.bytes, args)
            .filter(|payload| payload.first() == Some(&b'M'))
            .and_then(|payload| quoted_segments(codec, payload).into_iter().next())
            .map(|raw| decode_text(codec, tunnel, raw).0);
        out.push(literal);
    }
    out
}

fn decode_text(
    codec: yu_format::Codec,
    tunnel: Option<&yu_format::text::TunnelTable>,
    bytes: &[u8],
) -> (String, usize) {
    let (chars, invalid) = match tunnel {
        Some(tunnel) => yu_format::TextCodec::with_tunnel(codec, tunnel).decode_lossy(bytes),
        None => codec.decode_lossy(bytes),
    };
    (chars.into_iter().collect(), invalid)
}

fn text_literal_ok(text: &str, invalid: usize) -> bool {
    if invalid > 0 || text.is_empty() || text.starts_with("es.") {
        return false;
    }

    if text.len() == 1 && text.is_ascii() && !text.chars().next().unwrap().is_ascii_alphanumeric() {
        return false;
    }
    if text
        .chars()
        .any(|c| c.is_control() && c != '\t' && c != '\r' && c != '\n')
    {
        return false;
    }

    if text.contains('\u{5C}') || text.contains('/') {
        return false;
    }

    if text.contains('.')
        && text
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_' || c == '.')
    {
        return false;
    }
    true
}

fn looks_binary(bytes: &[u8]) -> bool {
    bytes.len() > 4096
        || bytes
            .iter()
            .any(|b| *b < 0x20 && *b != b'\t' && *b != b'\r' && *b != b'\n')
}

fn export_scenarios(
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

fn is_scenario_dir(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "scenario" || lower.ends_with("_scenario")
}

fn scenario_variant(dir: &str, fallback: yu_format::Codec) -> (String, yu_format::Codec) {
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

fn output_rel_prefix(project: &Project, out: &Path) -> Option<Vec<u8>> {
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
        LookupKey::new(dir_bytes, CODEC)
            .map_err(|e| Failure::runtime(format!("invalid directory key: {e}")))?
    };
    let entries = match source.list(&key) {
        Ok(entries) => entries,
        Err(diag) if diag.is_missing() => return Ok(()),
        Err(diag) => {
            return Err(Failure::runtime(format!(
                "failed to list {display}: {diag}"
            )))
        }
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
            let inside = child.starts_with(skip)
                && (child.len() == skip.len() || child.get(skip.len()) == Some(&b'/'));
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
    let key = LookupKey::new(dir_bytes, CODEC)
        .map_err(|e| Failure::runtime(format!("invalid directory key: {e}")))?;
    let entries = match source.list(&key) {
        Ok(entries) => entries,
        Err(diag) if diag.is_missing() => return Ok(()),
        Err(diag) => {
            return Err(Failure::runtime(format!(
                "failed to list {dir_display}: {diag}"
            )))
        }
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

fn display_name(bytes: &[u8]) -> String {
    yu_format::Codec::Cp932
        .decode_lossy(bytes)
        .0
        .into_iter()
        .collect()
}

#[allow(unused_assignments)]
fn extract_scenario_lines(
    bytes: &[u8],
    codec: yu_format::Codec,
    tunnel: Option<&yu_format::text::TunnelTable>,
    file: &str,
    warnings: &mut Vec<String>,
) -> Vec<(u32, u32, String, String, String, String, String)> {
    let mut out = Vec::new();
    let mut in_block = false;
    let mut scene = String::new();
    let mut line_no = 0u32;
    let mut label = String::new();
    for raw in bytes.split(|b| *b == b'\n') {
        line_no += 1;
        let mut line_seq = 0u32;
        let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
        let (line, invalid) = decode_text(codec, tunnel, raw);
        let cleaned = clean_line(&line, &mut in_block);
        if let Some(rest) = cleaned.trim_start().strip_prefix('#') {
            let name = rest.trim().to_string();
            if scene.is_empty() {
                scene = name.clone();
            }
            label = name;
        }
        let mut line_units = 0usize;
        for (macro_name, text) in extract_macros(&cleaned) {
            let upper = macro_name.to_ascii_uppercase();
            if !(upper.starts_with('L') && upper.len() <= 3) {
                continue;
            }
            out.push((
                line_no,
                line_seq,
                scene.clone(),
                label.clone(),
                "macro".to_string(),
                upper,
                text,
            ));
            line_seq += 1;
            line_units += 1;
        }
        if line_units == 0 {
            let trimmed = cleaned.trim();
            if !trimmed.is_empty() && !trimmed.starts_with('#') {
                let (command, text) = split_leading_command(trimmed);
                if let Some(text) = text {
                    out.push((
                        line_no,
                        line_seq,
                        scene.clone(),
                        label.clone(),
                        "text".to_string(),
                        command.unwrap_or_else(|| "-".to_string()),
                        text,
                    ));
                    line_seq += 1;
                    line_units += 1;
                }
            }
        }
        if line_units > 0 && invalid > 0 {
            warnings.push(format!(
                "{file} line {line_no}: {} bytes failed to decode under {} (the line contains dialogue)",
                invalid,
                codec.as_str()
            ));
        }
    }
    out
}

fn split_leading_command(line: &str) -> (Option<String>, Option<String>) {
    let mut chars: Vec<char> = line.chars().collect();
    let mut command = None;
    loop {
        let trimmed: String = chars.iter().skip_while(|c| c.is_whitespace()).collect();
        if !trimmed.starts_with('\u{5C}') {
            let text = trimmed.trim().to_string();
            return (command, (!text.is_empty()).then_some(text));
        }
        let Some((name, end)) = leading_command_end(&trimmed) else {
            return (command, None);
        };
        if command.is_none() {
            command = Some(name);
        }
        chars = trimmed.chars().skip(end).collect();
        if chars.iter().all(|c| c.is_whitespace()) {
            return (command, None);
        }
    }
}

fn leading_command_end(line: &str) -> Option<(String, usize)> {
    let chars: Vec<char> = line.chars().collect();
    if chars.first() != Some(&'\u{5C}') {
        return None;
    }
    let mut i = 1usize;
    let mut name = String::new();
    while i < chars.len()
        && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '.')
    {
        name.push(chars[i]);
        i += 1;
    }
    if name.is_empty() {
        return None;
    }
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    if chars.get(i) != Some(&'(') {
        return Some((name, i));
    }
    let mut depth = 0i32;
    let mut in_string = false;
    let mut j = i;
    while j < chars.len() {
        let c = chars[j];
        if in_string {
            match c {
                '\u{5C}' => {
                    j += 2;
                    continue;
                }
                '"' => in_string = false,
                _ => {}
            }
            j += 1;
            continue;
        }
        match c {
            '"' => in_string = true,
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some((name, j + 1));
                }
            }
            _ => {}
        }
        j += 1;
    }
    Some((name, chars.len()))
}

fn clean_line(line: &str, in_block: &mut bool) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    let mut in_string = false;
    while i < chars.len() {
        let c = chars[i];
        if *in_block {
            if c == '*' && chars.get(i + 1) == Some(&'/') {
                *in_block = false;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if in_string {
            out.push(c);
            if c == '\\' {
                if let Some(next) = chars.get(i + 1) {
                    out.push(*next);
                }
                i += 2;
                continue;
            }
            if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'*') {
            *in_block = true;
            i += 2;
            continue;
        }
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            break;
        }
        if c == '"' {
            in_string = true;
        }
        out.push(c);
        i += 1;
    }
    out
}

fn extract_macros(line: &str) -> Vec<(String, String)> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] != '\\' {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        let mut name = String::new();
        while j < chars.len() && chars[j].is_ascii_alphabetic() && name.len() < 8 {
            name.push(chars[j]);
            j += 1;
        }
        let mut k = j;
        while k < chars.len() && chars[k].is_whitespace() {
            k += 1;
        }
        if !name.is_empty() && chars.get(k) == Some(&'(') {
            let mut m = k + 1;
            while m < chars.len() && chars[m].is_whitespace() {
                m += 1;
            }
            if chars.get(m) == Some(&'"') {
                let mut text = String::new();
                let mut n = m + 1;
                let mut closed = false;
                while n < chars.len() {
                    let c = chars[n];
                    if c == '\\' {
                        match chars.get(n + 1) {
                            Some('"') => text.push('"'),
                            Some('\\') => text.push('\\'),
                            Some(other) => {
                                text.push('\\');
                                text.push(*other);
                            }
                            None => text.push('\\'),
                        }
                        n += 2;
                        continue;
                    }
                    if c == '"' {
                        closed = true;
                        n += 1;
                        break;
                    }
                    text.push(c);
                    n += 1;
                }
                if closed {
                    out.push((name, text));
                    i = n;
                    continue;
                }
            }
        }
        i = j.max(i + 1);
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn export_characters(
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
fn export_runtime_characters(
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

fn write_character_outputs(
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
    let mut by_variant: std::collections::BTreeMap<&str, Vec<[String; 8]>> =
        std::collections::BTreeMap::new();
    for row in rows {
        by_variant
            .entry(row[0].as_str())
            .or_default()
            .push(row.clone());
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

fn character_variant(path: &str, fallback: yu_format::Codec) -> (String, yu_format::Codec) {
    let lower = path.to_ascii_lowercase();
    if lower.contains("_cn") || lower.contains("_chs") {
        ("cn".into(), yu_format::Codec::Gbk)
    } else if lower.contains("_tw") || lower.contains("_cht") {
        ("tw".into(), yu_format::Codec::Big5)
    } else {
        ("base".into(), fallback)
    }
}

#[allow(clippy::too_many_arguments)]
fn extract_character_rows(
    script: &yu_format::DecodedScript,
    args: &[u8],
    variant: &str,
    table: &str,
    codec: yu_format::Codec,
    tunnel: Option<&yu_format::text::TunnelTable>,
    sid: u32,
    name_api: &str,
    mark_api: &str,
    match_arg: usize,
    name_arg: usize,
) -> (Vec<[String; 8]>, Vec<[String; 5]>) {
    let mut rows = Vec::new();
    let mut marks = Vec::new();
    let mut index = 0u32;
    let mut mark_order = 0u32;
    for (pc, group) in script.groups.iter().enumerate() {
        let labels = group_literals(group, args, codec, tunnel);
        let is_gosub = group.command.eq_ignore_ascii_case("GOSUB");
        let has_name = is_gosub
            && labels
                .iter()
                .any(|text| text.eq_ignore_ascii_case(name_api));
        let has_mark = is_gosub
            && !mark_api.is_empty()
            && labels
                .iter()
                .any(|text| text.eq_ignore_ascii_case(mark_api));
        if has_name {
            let params = group_arg_literals(group, args, codec, tunnel);
            let display = params.get(match_arg).cloned().flatten().unwrap_or_default();
            let name = params.get(name_arg).cloned().flatten().unwrap_or_default();
            if display.is_empty() {
                continue;
            }
            rows.push([
                variant.to_string(),
                table.to_string(),
                index.to_string(),
                display,
                name,
                sid.to_string(),
                pc.to_string(),
                codec.as_str().to_string(),
            ]);
            index += 1;
        } else if has_mark {
            let mark: Vec<String> = labels
                .into_iter()
                .filter(|text| !text.is_empty() && !text.eq_ignore_ascii_case(mark_api))
                .collect();
            for text in mark {
                marks.push([
                    variant.to_string(),
                    table.to_string(),
                    mark_order.to_string(),
                    codec.as_str().to_string(),
                    text,
                ]);
                mark_order += 1;
            }
        }
    }
    (rows, marks)
}

fn extract_choice_rows(
    group: &yu_format::Group,
    pc: usize,
    args: &[u8],
    codec: yu_format::Codec,
    tunnel: Option<&yu_format::text::TunnelTable>,
    sid: u32,
) -> Vec<[String; 5]> {
    if group.command.as_ref() != "GOSUB" {
        return Vec::new();
    }
    let label = group
        .windows
        .iter()
        .find(|window| window.bytes[4..8] != [0, 0, 0, 0])
        .and_then(|window| window_payload(&window.bytes, args))
        .and_then(|payload| quoted_segments(codec, payload).first().copied())
        .map(|bytes| decode_text(codec, tunnel, bytes).0)
        .unwrap_or_default();
    let upper = label.trim().to_ascii_uppercase();
    if upper != "ES.SEL.SET" && upper != "ES.CSEL.SET" {
        return Vec::new();
    }
    let mut rows = Vec::new();
    let mut arg = 0u32;
    for window in group.windows.iter().skip(1) {
        if window.bytes[4..8] == [0, 0, 0, 0] {
            continue;
        }
        if let Some(payload) = window_payload(&window.bytes, args) {
            if let Some(raw) = quoted_segments(codec, payload).first() {
                let (text, _) = decode_text(codec, tunnel, raw);
                if !text.trim().is_empty() {
                    rows.push([
                        sid.to_string(),
                        pc.to_string(),
                        arg.to_string(),
                        text,
                        codec.as_str().to_string(),
                    ]);
                }
            }
        }
        arg += 1;
    }
    rows
}

const CHARACTER_HEADER: [&str; 8] = [
    "variant",
    "table",
    "index",
    "display",
    "name",
    "script_id",
    "pc",
    "codec",
];

fn safe_name(path: &str) -> String {
    let mut out = String::new();
    for ch in path.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == '.' {
            out.push(ch);
        } else if ch == '/' || ch == '\\' {
            out.push('_');
        } else {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "unnamed".into()
    } else {
        trimmed
    }
}

fn write_text(path: &Path, text: &str) -> Result<(), Failure> {
    let mut bytes = Vec::with_capacity(text.len() + 3);
    bytes.extend_from_slice(BOM);
    bytes.extend_from_slice(text.as_bytes());
    std::fs::write(path, bytes)
        .map_err(|e| Failure::runtime(format!("failed to write {}: {e}", path.display())))
}

fn csv_escape(field: &str) -> String {
    if field
        .chars()
        .any(|c| c == ',' || c == '"' || c == '\n' || c == '\r')
    {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

fn write_csv<const N: usize>(
    path: &Path,
    header: &[&str; N],
    rows: &[[String; N]],
) -> Result<(), Failure> {
    let mut text = String::new();
    text.push_str(
        &header
            .iter()
            .map(|h| csv_escape(h))
            .collect::<Vec<_>>()
            .join(","),
    );
    text.push_str("\r\n");
    for row in rows {
        text.push_str(
            &row.iter()
                .map(|field| csv_escape(field))
                .collect::<Vec<_>>()
                .join(","),
        );
        text.push_str("\r\n");
    }
    write_text(path, &text)
}

#[allow(clippy::too_many_arguments)]
fn write_translate_json(
    project: &Project,
    out: &Path,
    codec: yu_format::Codec,
    report: &ExportReport,
    text_rows: &[[String; 7]],
    scenario_rows: &[[String; 10]],
    character_rows: &[[String; 8]],
    character_marks: &[[String; 5]],
    choice_rows: &[[String; 5]],
    literal_rows: &[[String; 9]],
    profile: Option<&TextProfile>,
) -> Result<(), Failure> {
    let number = |value: &str| -> Value { Value::Number(value.parse::<f64>().unwrap_or(0.0)) };

    let mut root = BTreeMap::new();
    root.insert("schema".into(), Value::String("yuris-translate-2".into()));
    let mut meta = BTreeMap::new();
    meta.insert(
        "project_root".into(),
        Value::String(project.root().display().to_string()),
    );
    meta.insert(
        "data_root".into(),
        Value::String(project.data_root().display().to_string()),
    );
    meta.insert("text_codec".into(), Value::String(codec.as_str().into()));
    meta.insert(
        "text_codec_source".into(),
        Value::String(report.text_codec_source.clone()),
    );
    meta.insert("text_tunnel".into(), Value::Bool(report.text_tunnel));
    meta.insert(
        "script_key".into(),
        Value::String(report.script_key_hex.clone()),
    );
    meta.insert(
        "script_key_source".into(),
        Value::String(report.script_key_source.clone()),
    );
    let mut counts = BTreeMap::new();
    counts.insert(
        "characters".into(),
        Value::Number(character_rows.len() as f64),
    );
    counts.insert("word_units".into(), Value::Number(text_rows.len() as f64));
    counts.insert(
        "scenario_units".into(),
        Value::Number(scenario_rows.len() as f64),
    );
    counts.insert(
        "text".into(),
        Value::Number((text_rows.len() + scenario_rows.len()) as f64),
    );
    counts.insert("choices".into(), Value::Number(choice_rows.len() as f64));
    counts.insert("literals".into(), Value::Number(literal_rows.len() as f64));
    meta.insert("counts".into(), Value::Object(counts));
    let mut mark_seen = std::collections::BTreeSet::new();
    let mut mark_items = Vec::new();
    for row in character_marks {
        if mark_seen.insert((row[0].clone(), row[4].clone())) {
            let mut item = BTreeMap::new();
            item.insert("variant".into(), Value::String(row[0].clone()));
            item.insert("mark".into(), Value::String(row[4].clone()));
            mark_items.push(Value::Object(item));
        }
    }
    meta.insert("character_marks".into(), Value::Array(mark_items));
    if let Some(profile) = profile {
        let mut pipeline = BTreeMap::new();
        if let Some(value) = &profile.adapter {
            pipeline.insert("adapter".into(), Value::String(value.clone()));
        }
        if let Some(codec) = profile.codec {
            pipeline.insert("codec".into(), Value::String(codec.as_str().to_string()));
        }
        if let Some(codec) = profile.script_codec {
            pipeline.insert(
                "script_codec".into(),
                Value::String(codec.as_str().to_string()),
            );
        }
        if let Some(value) = &profile.char_def {
            pipeline.insert("char_def".into(), Value::String(value.clone()));
        }
        if let Some(value) = &profile.text_define {
            pipeline.insert("text_define".into(), Value::String(value.clone()));
        }
        if let Some(value) = &profile.name_api {
            pipeline.insert("name_api".into(), Value::String(value.clone()));
        }
        if let Some(value) = &profile.mark_api {
            pipeline.insert("mark_api".into(), Value::String(value.clone()));
        }
        if let (Some(match_arg), Some(name_arg)) = (profile.match_arg, profile.name_arg) {
            let mut mapping = BTreeMap::new();
            mapping.insert("match".into(), Value::Number(match_arg as f64));
            mapping.insert("name".into(), Value::Number(name_arg as f64));
            pipeline.insert("arg_mapping".into(), Value::Object(mapping));
        }
        if !profile.marks.is_empty() {
            pipeline.insert(
                "marks".into(),
                Value::Array(
                    profile
                        .marks
                        .iter()
                        .map(|mark| Value::String(mark.clone()))
                        .collect(),
                ),
            );
        }
        if let Some(ruby) = &profile.ruby {
            let mut markers = BTreeMap::new();
            markers.insert("open".into(), Value::String(ruby.open.clone()));
            markers.insert("mid".into(), Value::String(ruby.mid.clone()));
            markers.insert("close".into(), Value::String(ruby.close.clone()));
            pipeline.insert("ruby".into(), Value::Object(markers));
        }
        if let Some(separator) = &profile.two_part_separator {
            pipeline.insert(
                "two_part_separator".into(),
                Value::String(separator.clone()),
            );
        }
        meta.insert("text_pipeline".into(), Value::Object(pipeline));
    }
    root.insert("meta".into(), Value::Object(meta));

    let mut characters = Vec::with_capacity(character_rows.len());
    for row in character_rows {
        let mut item = BTreeMap::new();
        item.insert(
            "key".into(),
            Value::String(format!("character:{}:{}:{}", row[0], row[1], row[2])),
        );
        item.insert("variant".into(), Value::String(row[0].clone()));
        item.insert("table".into(), Value::String(row[1].clone()));
        item.insert("index".into(), number(&row[2]));
        item.insert("match".into(), Value::String(row[3].clone()));
        item.insert("name".into(), Value::String(row[4].clone()));
        item.insert("script_id".into(), number(&row[5]));
        item.insert("pc".into(), number(&row[6]));
        item.insert("codec".into(), Value::String(row[7].clone()));
        item.insert("match_translation".into(), Value::String(String::new()));
        item.insert("name_translation".into(), Value::String(String::new()));
        characters.push(Value::Object(item));
    }
    root.insert("characters".into(), Value::Array(characters));

    let mut choices = Vec::with_capacity(choice_rows.len());
    for row in choice_rows {
        let mut item = BTreeMap::new();
        item.insert(
            "key".into(),
            Value::String(format!("choice:s{}:pc{}:arg{}", row[0], row[1], row[2])),
        );
        item.insert("script_id".into(), number(&row[0]));
        item.insert("pc".into(), number(&row[1]));
        item.insert("arg".into(), number(&row[2]));
        item.insert("codec".into(), Value::String(row[4].clone()));
        item.insert("text".into(), Value::String(row[3].clone()));
        item.insert("translation".into(), Value::String(String::new()));
        choices.push(Value::Object(item));
    }
    root.insert("choices".into(), Value::Array(choices));

    let mut literals = Vec::with_capacity(literal_rows.len());
    for row in literal_rows {
        let mut item = BTreeMap::new();
        item.insert(
            "key".into(),
            Value::String(format!(
                "literal:s{}:pc{}:w{}:s{}",
                row[0], row[2], row[4], row[5]
            )),
        );
        item.insert("script_id".into(), number(&row[0]));
        item.insert("script_path".into(), Value::String(row[1].clone()));
        item.insert("pc".into(), number(&row[2]));
        item.insert("command".into(), Value::String(row[3].clone()));
        item.insert("window".into(), number(&row[4]));
        item.insert("segment".into(), number(&row[5]));
        item.insert("codec".into(), Value::String(row[6].clone()));
        item.insert("text".into(), Value::String(row[7].clone()));
        item.insert("context".into(), Value::String(row[8].clone()));
        item.insert("translation".into(), Value::String(String::new()));
        literals.push(Value::Object(item));
    }
    root.insert("literals".into(), Value::Array(literals));

    let mut text = Vec::with_capacity(text_rows.len() + scenario_rows.len());
    for row in text_rows {
        let mut item = BTreeMap::new();
        item.insert(
            "key".into(),
            Value::String(format!("word:s{}:pc{}", row[0], row[2])),
        );
        item.insert("source".into(), Value::String("word".into()));
        item.insert("script_id".into(), number(&row[0]));
        item.insert("script_path".into(), Value::String(row[1].clone()));
        item.insert("pc".into(), number(&row[2]));
        item.insert("unit".into(), number(&row[3]));
        item.insert("line".into(), number(&row[4]));
        item.insert("codec".into(), Value::String(row[5].clone()));
        item.insert("text".into(), Value::String(row[6].clone()));
        item.insert("translation".into(), Value::String(String::new()));
        text.push(Value::Object(item));
    }
    for row in scenario_rows {
        let mut item = BTreeMap::new();
        item.insert(
            "key".into(),
            Value::String(format!(
                "scenario:{}:{}:{}:{}",
                row[0], row[1], row[2], row[3]
            )),
        );
        item.insert("source".into(), Value::String("scenario".into()));
        item.insert("variant".into(), Value::String(row[0].clone()));
        item.insert("file".into(), Value::String(row[1].clone()));
        item.insert("line".into(), number(&row[2]));
        item.insert("seq".into(), number(&row[3]));
        item.insert("kind".into(), Value::String(row[4].clone()));
        item.insert("macro".into(), Value::String(row[5].clone()));
        item.insert("scene".into(), Value::String(row[6].clone()));
        item.insert("label".into(), Value::String(row[7].clone()));
        item.insert("codec".into(), Value::String(row[8].clone()));
        item.insert("text".into(), Value::String(row[9].clone()));
        item.insert("translation".into(), Value::String(String::new()));
        text.push(Value::Object(item));
    }
    root.insert("text".into(), Value::Array(text));

    let serialized = json::to_pretty(&Value::Object(root));
    std::fs::write(out.join("translate.json"), serialized)
        .map_err(|e| Failure::runtime(format!("failed to write translate.json: {e}")))
}

fn write_manifest(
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
    root.insert(
        "text_codec".into(),
        Value::String(report.text_codec.as_str().into()),
    );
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
    root.insert(
        "script_key".into(),
        Value::String(report.script_key_hex.clone()),
    );
    root.insert(
        "script_key_source".into(),
        Value::String(report.script_key_source.clone()),
    );
    root.insert(
        "include_literals".into(),
        Value::Bool(options.include_literals),
    );
    let mut counts = BTreeMap::new();
    counts.insert("scripts".into(), Value::Number(report.scripts as f64));
    counts.insert("text_units".into(), Value::Number(report.text_units as f64));
    counts.insert(
        "literal_units".into(),
        Value::Number(report.literal_units as f64),
    );
    counts.insert(
        "literal_skipped".into(),
        Value::Number(report.literal_skipped as f64),
    );
    counts.insert(
        "scenario_files".into(),
        Value::Number(report.scenario_files as f64),
    );
    counts.insert(
        "scenario_units".into(),
        Value::Number(report.scenario_units as f64),
    );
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
        Value::Array(
            report
                .skipped
                .iter()
                .map(|s| Value::String(s.clone()))
                .collect(),
        ),
    );
    root.insert(
        "warnings".into(),
        Value::Array(
            report
                .warnings
                .iter()
                .map(|s| Value::String(s.clone()))
                .collect(),
        ),
    );
    let text = json::to_pretty(&Value::Object(root));
    std::fs::write(out.join("manifest.json"), text)
        .map_err(|e| Failure::runtime(format!("failed to write manifest.json: {e}")))
}

pub fn summary(report: &ExportReport) -> String {
    let codec_label = if report.text_tunnel {
        format!("{}+tunnel", report.text_codec_source)
    } else {
        report.text_codec_source.clone()
    };
    format!(
        "export: scripts={} text={} literals={} scenario={}({} files) characters={}({} variants) codec={}({})",
        report.scripts,
        report.text_units,
        format!("{}(skipped {})", report.literal_units, report.literal_skipped),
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

pub fn default_output_dir(project_root: &Path) -> PathBuf {
    project_root.join("export-text")
}

fn sanitized_rel_path(rel: &str) -> PathBuf {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenario_macro_extracts_quotes_and_escapes() {
        let line = "\\LC(\"a\\\"b\") \\VO(x) // tail";
        let macros = extract_macros(line);
        assert_eq!(macros, vec![("LC".to_string(), "a\"b".to_string())]);
    }

    #[test]
    fn scenario_block_comment_skips_lines() {
        let mut in_block = false;
        assert_eq!(clean_line("/* \\LC(\"x\")", &mut in_block), "");
        assert_eq!(clean_line("\\LC(\"y\") */", &mut in_block), "");
        assert_eq!(clean_line("\\LC(\"z\")", &mut in_block), "\\LC(\"z\")");
    }

    #[test]
    fn scenario_splits_bare_and_inline_text() {
        let (command, text) = split_leading_command(r"\VO(x)【名】「…」");
        assert_eq!(command.as_deref(), Some("VO"));
        assert_eq!(text.as_deref(), Some("【名】「…」"));
        let (command, text) = split_leading_command(r"\BGM(x)");
        assert_eq!(command.as_deref(), Some("BGM"));
        assert_eq!(text, None);
        let (command, text) = split_leading_command("bare text line");
        assert_eq!(command, None);
        assert_eq!(text.as_deref(), Some("bare text line"));
    }

    #[test]
    fn literal_payload_splits_adjacent_quotes() {
        let payload = vec![b'M', 6, 0x00, 0x22, b'a', 0x22, 0x22, b'b', 0x22];
        let segments = quoted_segments(yu_format::Codec::Cp932, &payload);
        assert_eq!(segments, vec![&b"a"[..], &b"b"[..]]);
    }

    #[test]
    fn literal_payload_supports_backtick_and_single_quote() {
        let payload = vec![b'M', 0x06, 0x00, 0x60, b'a', 0x60, 0x27, b'b', 0x27];
        let segments = quoted_segments(yu_format::Codec::Cp932, &payload);
        assert_eq!(segments, vec![&b"a"[..], &b"b"[..]]);
    }

    #[test]
    fn gosub_arg_literals_keep_positions_for_empty_and_dynamic_params() {
        let mut args = Vec::new();
        let mut push = |text: &str| -> (u32, u32) {
            let encoded = yu_format::Codec::Cp932.encode_lossy(text, b"test");
            let mut quoted = vec![b'"'];
            quoted.extend_from_slice(&encoded);
            quoted.push(b'"');
            let mut payload = vec![b'M'];
            payload.extend(u16::try_from(quoted.len()).unwrap().to_le_bytes());
            payload.extend_from_slice(&quoted);
            let offset = u32::try_from(args.len()).unwrap();
            let len = u32::try_from(payload.len()).unwrap();
            args.extend_from_slice(&payload);
            (len, offset)
        };
        let window = |len: u32, offset: u32| {
            let mut bytes = [0u8; 12];
            bytes[0..2].copy_from_slice(&1u16.to_le_bytes());
            bytes[4..8].copy_from_slice(&len.to_le_bytes());
            bytes[8..12].copy_from_slice(&offset.to_le_bytes());
            yu_format::Window { bytes }
        };

        let (label_len, label_off) = push("es.CHAR.NAME");
        let (display_len, display_off) = push("【優理】");
        let (name_len, name_off) = push("");
        let (cg_len, cg_off) = push("c01");
        let dynamic_off = u32::try_from(args.len()).unwrap();
        args.extend_from_slice(b"H\0\0\0");
        let group = yu_format::Group {
            command: "GOSUB".into(),
            windows: vec![
                window(label_len, label_off),
                window(display_len, display_off),
                window(name_len, name_off),
                window(cg_len, cg_off),
                window(0, 0),
                window(4, dynamic_off),
            ],
        };
        let params = group_arg_literals(&group, &args, yu_format::Codec::Cp932, None);
        assert_eq!(
            params,
            vec![
                Some("【優理】".to_string()),
                Some(String::new()),
                Some("c01".to_string()),
                None
            ]
        );
    }

    #[test]
    fn text_quoted_segments_reads_script_quote_styles() {
        let line = br#"\CHAR.NAME("A", 'B', `C`) // D"#;
        assert_eq!(
            text_quoted_segments(line),
            vec![&b"A"[..], &b"B"[..], &b"C"[..]]
        );
    }

    #[test]
    fn text_profile_parses_mixed_codecs_and_markers() {
        let raw = r#"{
            "adapter": "eris",
            "codec": "gbk",
            "script_codec": "cp932",
            "char_def": "script/UserDefine/キャラ名定義.txt",
            "text_define": "script/UserDefine/メイン定義.txt",
            "name_api": "es.CHAR.NAME",
            "mark_api": "es.CHAR.NAME.MARK.SET",
            "arg_mapping": { "match": 0, "name": 1, "cg": 2 },
            "marks": ["「", "『", "（"],
            "two_part": { "separator": "／", "enabled": true },
            "ruby": { "open": "≪", "mid": "／", "close": "≫" }
        }"#;
        let value = json::parse(raw).unwrap();
        let profile = TextProfile::from_json(&value).unwrap();
        assert_eq!(profile.adapter.as_deref(), Some("eris"));
        assert_eq!(profile.codec, Some(yu_format::Codec::Gbk));
        assert_eq!(profile.script_codec, Some(yu_format::Codec::Cp932));
        assert_eq!(profile.name_api.as_deref(), Some("es.CHAR.NAME"));
        assert_eq!(profile.mark_api.as_deref(), Some("es.CHAR.NAME.MARK.SET"));
        assert_eq!(profile.match_arg, Some(0));
        assert_eq!(profile.name_arg, Some(1));
        assert_eq!(profile.marks, vec!["「", "『", "（"]);
        assert_eq!(profile.two_part_separator.as_deref(), Some("／"));
        assert_eq!(
            profile.ruby,
            Some(RubyMarkers {
                open: "≪".into(),
                mid: "／".into(),
                close: "≫".into(),
            })
        );
    }

    #[test]
    fn text_profile_rejects_invalid_codec() {
        let value = json::parse(r#"{"script_codec":"unknown"}"#).unwrap();
        assert!(TextProfile::from_json(&value).is_err());
    }

    #[test]
    fn text_codec_choice_parses() {
        assert_eq!(
            TextCodecChoice::parse("gbk").unwrap(),
            TextCodecChoice::Fixed(yu_format::Codec::Gbk)
        );

        assert_eq!(
            TextCodecChoice::parse("utf8").unwrap(),
            TextCodecChoice::Fixed(yu_format::Codec::Utf8)
        );
    }
}
