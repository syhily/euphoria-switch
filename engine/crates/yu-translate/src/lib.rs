use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use yu_format::json::{self as json, Value};

mod bindings;
pub mod review;
mod terms;
pub mod tools;

pub const SCHEMA_V1: &str = "yuris-translate-1";
pub const SCHEMA_V2: &str = "yuris-translate-2";

const GROUPS: [&str; 3] = ["characters", "choices", "literals"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub characters: usize,
    pub choices: usize,
    pub literals: usize,
    pub text: usize,
    pub scenes: usize,
}

pub fn pack(input: &Path, output: &Path) -> Result<Counts, String> {
    let metadata_path = input.join("metadata.json");
    let metadata = read_json(&metadata_path)?;
    let schema = metadata.get("schema").and_then(Value::as_str);
    if schema != Some(SCHEMA_V1) && schema != Some(SCHEMA_V2) {
        return Err(format!(
            "schema of {} is not `{SCHEMA_V1}` or `{SCHEMA_V2}`",
            metadata_path.display()
        ));
    }
    let Value::Object(mut root) = metadata else {
        return Err(format!(
            "root of {} must be an object",
            metadata_path.display()
        ));
    };

    let mut counts = Counts::default();
    for group in GROUPS {
        let entries = load_entries(&input.join(group).join(format!("{group}.jsonl")))?;
        match group {
            "characters" => counts.characters = entries.len(),
            "choices" => counts.choices = entries.len(),
            _ => counts.literals = entries.len(),
        }
        root.insert(group.to_owned(), Value::Array(entries));
    }

    let scenes_dir = input.join("scenes");
    let scene_files = scene_files(&scenes_dir)?;
    counts.scenes = scene_files.len();
    let mut text = Vec::new();
    let mut keys = BTreeSet::new();
    for path in &scene_files {
        load_entries_into(path, &mut keys, &mut text)?;
    }
    counts.text = text.len();
    root.insert("text".to_owned(), Value::Array(text));

    let mut packed = json::to_compact(&Value::Object(root));
    packed.push('\n');
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("failed to create {}: {error}", parent.display()))?;
    }
    fs::write(output, packed)
        .map_err(|error| format!("failed to write {}: {error}", output.display()))?;
    Ok(counts)
}

fn scene_files(scenes_dir: &Path) -> Result<Vec<PathBuf>, String> {
    let read = fs::read_dir(scenes_dir)
        .map_err(|error| format!("failed to read {}: {error}", scenes_dir.display()))?;
    let mut files: Vec<(u32, PathBuf)> = Vec::new();
    for entry in read {
        let path = entry
            .map_err(|error| format!("failed to read {}: {error}", scenes_dir.display()))?
            .path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(stem) = name.strip_suffix(".jsonl") else {
            continue;
        };
        let Some(sid) = stem.strip_prefix('s') else {
            continue;
        };
        if sid.is_empty() || !sid.bytes().all(|byte| byte.is_ascii_digit()) {
            continue;
        }
        let sid: u32 = sid
            .parse()
            .map_err(|error| format!("{}: invalid scene number: {error}", path.display()))?;
        files.push((sid, path));
    }
    files.sort_by_key(|(sid, _)| *sid);
    Ok(files.into_iter().map(|(_, path)| path).collect())
}

fn read_json(path: &Path) -> Result<Value, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    json::parse(&text).map_err(|error| format!("{} is not valid JSON: {error}", path.display()))
}

fn load_entries(path: &Path) -> Result<Vec<Value>, String> {
    let mut entries = Vec::new();
    load_entries_into(path, &mut BTreeSet::new(), &mut entries)?;
    Ok(entries)
}

fn load_entries_into(
    path: &Path,
    keys: &mut BTreeSet<String>,
    entries: &mut Vec<Value>,
) -> Result<(), String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    for (index, line) in text.lines().enumerate() {
        let line_number = index + 1;
        if line.trim().is_empty() {
            continue;
        }
        let value = json::parse(line).map_err(|error| {
            format!("{}:{line_number}: not valid JSON: {error}", path.display())
        })?;
        let Value::Object(entry) = &value else {
            return Err(format!(
                "{}:{line_number}: each line must be a JSON object",
                path.display()
            ));
        };
        let Some(key) = entry.get("key").and_then(Value::as_str) else {
            return Err(format!(
                "{}:{line_number}: entry is missing the string `key`",
                path.display()
            ));
        };
        if !keys.insert(key.to_owned()) {
            return Err(format!(
                "{}:{line_number}: duplicate key `{key}`",
                path.display()
            ));
        }
        entries.push(value);
    }
    Ok(())
}

const USAGE: &str = "\
usage: yu-translate pack [--input <dir>] [--output <file>]
       pack-translation [--input <dir>] [--output <file>]

Defaults: input switch/assets/translate, output target/translate/translate.json.
Input layout: metadata.json + <group>/<group>.jsonl + scenes/s<scene>.jsonl
(*.jp.jsonl and *.human.jsonl under scenes/ are review references and are ignored).";

pub fn pack_cli(mut args: impl Iterator<Item = String>, root: PathBuf) -> Result<(), String> {
    let mut input = root.join("switch/assets/translate");
    let mut output = root.join("target/translate/translate.json");
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--input" => input = value(&mut args, "--input")?.into(),
            "--output" => output = value(&mut args, "--output")?.into(),
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            other => return Err(format!("unknown argument `{other}`\n{USAGE}")),
        }
    }

    let counts = pack(&input, &output)?;
    println!(
        "wrote {} (characters={} choices={} literals={} text={} scenes={})",
        output.display(),
        counts.characters,
        counts.choices,
        counts.literals,
        counts.text,
        counts.scenes
    );
    Ok(())
}

fn value(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<String, String> {
    args.next()
        .ok_or_else(|| format!("{flag} requires an argument\n{USAGE}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("yu-translate-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("scenes")).unwrap();
        fs::write(
            dir.join("metadata.json"),
            r#"{"meta":{"text_codec":"cp932"},"schema":"yuris-translate-2"}"#,
        )
        .unwrap();
        for group in GROUPS {
            fs::create_dir_all(dir.join(group)).unwrap();
        }
        fs::write(
            dir.join("characters/characters.jsonl"),
            "{\"key\":\"character:1\",\"match_translation\":\"惠辅\"}\n",
        )
        .unwrap();
        fs::write(
            dir.join("choices/choices.jsonl"),
            "{\"key\":\"choice:1\",\"translation\":\"是\"}\n",
        )
        .unwrap();
        fs::write(
            dir.join("literals/literals.jsonl"),
            "{\"key\":\"literal:1\",\"translation\":\"确认\"}\n",
        )
        .unwrap();
        fs::write(
            dir.join("scenes/s2.jsonl"),
            "{\"key\":\"word:s2:pc1\",\"translation\":\"你好\"}\n",
        )
        .unwrap();
        fs::write(
            dir.join("scenes/s10.jsonl"),
            "{\"key\":\"word:s10:pc1\",\"translation\":\"再见\"}\n",
        )
        .unwrap();

        fs::write(
            dir.join("scenes/s2.jp.jsonl"),
            "{\"key\":\"word:s2:pc1\",\"japanese\":\"こんにちは\"}\n",
        )
        .unwrap();
        fs::write(
            dir.join("scenes/s2.human.jsonl"),
            "{\"key\":\"word:s2:pc1\",\"human\":\"你好\"}\n",
        )
        .unwrap();
        fs::write(dir.join("scenes/notes.txt"), "not a scene\n").unwrap();
        dir
    }

    #[test]
    fn packs_metadata_groups_and_ordered_scenes() {
        let input = fixture("ok");
        let output = input.join("out/translate.json");
        let counts = pack(&input, &output).unwrap();
        assert_eq!(
            counts,
            Counts {
                characters: 1,
                choices: 1,
                literals: 1,
                text: 2,
                scenes: 2
            }
        );
        let packed = fs::read_to_string(&output).unwrap();
        assert!(packed.ends_with('\n'));
        assert_eq!(
            packed.lines().count(),
            1,
            "the output must be single-line JSON"
        );
        let value = json::parse(&packed).unwrap();
        assert_eq!(value.get("schema").unwrap().as_str(), Some(SCHEMA_V2));
        let text = value.get("text").unwrap().as_array().unwrap();
        assert_eq!(text.len(), 2);

        assert_eq!(
            text.iter()
                .map(|e| e.get("key").unwrap().as_str().unwrap().to_owned())
                .collect::<Vec<_>>(),
            ["word:s2:pc1", "word:s10:pc1"]
        );
        let _ = fs::remove_dir_all(&input);
    }

    #[test]
    fn rejects_duplicate_keys_across_scenes() {
        let input = fixture("dup");
        fs::write(
            input.join("scenes/s11.jsonl"),
            "{\"key\":\"word:s2:pc1\",\"translation\":\"甲\"}\n",
        )
        .unwrap();
        let error = pack(&input, &input.join("out/translate.json")).unwrap_err();
        assert!(error.contains("duplicate key"), "{error}");
        let _ = fs::remove_dir_all(&input);
    }

    #[test]
    fn rejects_missing_scenes_dir() {
        let input = fixture("nosd");
        fs::remove_dir_all(input.join("scenes")).unwrap();
        let error = pack(&input, &input.join("out/translate.json")).unwrap_err();
        assert!(error.contains("scenes"), "{error}");
        let _ = fs::remove_dir_all(&input);
    }

    #[test]
    fn rejects_wrong_schema() {
        let input = fixture("schema");
        fs::write(input.join("metadata.json"), r#"{"schema":"other"}"#).unwrap();
        let error = pack(&input, &input.join("out/translate.json")).unwrap_err();
        assert!(error.contains("schema"), "{error}");
        let _ = fs::remove_dir_all(&input);
    }
}
