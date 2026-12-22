use std::collections::BTreeMap;
use std::path::Path;

use yu_engine::Failure;
use yu_engine::project::Project;
use yu_format::json;
use yu_format::json::Value;

use crate::export::ExportReport;
use crate::export::TextProfile;

pub(crate) struct TranslateJsonRows<'a> {
    pub codec: yu_format::Codec,
    pub report: &'a ExportReport,
    pub text_rows: &'a [[String; 7]],
    pub scenario_rows: &'a [[String; 10]],
    pub character_rows: &'a [[String; 8]],
    pub character_marks: &'a [[String; 5]],
    pub choice_rows: &'a [[String; 5]],
    pub literal_rows: &'a [[String; 9]],
    pub profile: Option<&'a TextProfile>,
}

pub(crate) fn write_translate_json(
    project: &Project,
    out: &Path,
    params: TranslateJsonRows<'_>,
) -> Result<(), Failure> {
    let TranslateJsonRows {
        codec,
        report,
        text_rows,
        scenario_rows,
        character_rows,
        character_marks,
        choice_rows,
        literal_rows,
        profile,
    } = params;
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
    meta.insert("script_key".into(), Value::String(report.script_key_hex.clone()));
    meta.insert(
        "script_key_source".into(),
        Value::String(report.script_key_source.clone()),
    );
    let mut counts = BTreeMap::new();
    counts.insert("characters".into(), Value::Number(character_rows.len() as f64));
    counts.insert("word_units".into(), Value::Number(text_rows.len() as f64));
    counts.insert("scenario_units".into(), Value::Number(scenario_rows.len() as f64));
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
            pipeline.insert("script_codec".into(), Value::String(codec.as_str().to_string()));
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
                Value::Array(profile.marks.iter().map(|mark| Value::String(mark.clone())).collect()),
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
            pipeline.insert("two_part_separator".into(), Value::String(separator.clone()));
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
            Value::String(format!("literal:s{}:pc{}:w{}:s{}", row[0], row[2], row[4], row[5])),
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
        item.insert("key".into(), Value::String(format!("word:s{}:pc{}", row[0], row[2])));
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
            Value::String(format!("scenario:{}:{}:{}:{}", row[0], row[1], row[2], row[3])),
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
