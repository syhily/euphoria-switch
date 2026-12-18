use super::*;
pub(crate) fn write_text(path: &Path, text: &str) -> Result<(), Failure> {
    let mut bytes = Vec::with_capacity(text.len() + 3);
    bytes.extend_from_slice(BOM);
    bytes.extend_from_slice(text.as_bytes());
    std::fs::write(path, bytes)
        .map_err(|e| Failure::runtime(format!("failed to write {}: {e}", path.display())))
}

pub(crate) fn write_csv<const N: usize>(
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
pub(crate) fn write_translate_json(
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
