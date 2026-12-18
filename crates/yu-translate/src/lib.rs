use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use yu_format::json::{self as json, Value};

mod bindings;
pub mod review;
pub mod terms;
pub mod tools;

pub const SCHEMA_V1: &str = "yuris-translate-1";
pub const SCHEMA_V2: &str = "yuris-translate-2";

pub const GROUPS: [&str; 3] = ["characters", "choices", "literals"];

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
