//! 把可编辑的 JSONL 翻译源合并成运行时 `translate.json`。
//!
//! 源目录约定(`patch/translate/`):
//!
//! - `metadata.json`:完整 JSON 文档,提供 `schema` 与 `meta` 段;
//! - `characters.jsonl` / `choices.jsonl` / `literals.jsonl` / `text.jsonl`:
//!   每行一个 JSON 对象,`key` 在同一文件内唯一。
//!
//! 输出是单行紧凑 JSON:字段布局与运行时装载器约定一致,`schema` 必须为
//! [`SCHEMA`],引擎按该值装载。

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use yu_json::{self as json, Value};

/// 运行时文件声明的 schema。
pub const SCHEMA: &str = "yuris-translate-1";

const GROUPS: [&str; 3] = ["characters", "choices", "literals"];

/// 各分组的条目数(与写入文件的一致)。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub characters: usize,
    pub choices: usize,
    pub literals: usize,
    pub text: usize,
}

/// 读取 `input` 下的翻译源并写到 `output`。
pub fn pack(input: &Path, output: &Path) -> Result<Counts, String> {
    let metadata_path = input.join("metadata.json");
    let metadata = read_json(&metadata_path)?;
    if metadata.get("schema").and_then(Value::as_str) != Some(SCHEMA) {
        return Err(format!(
            "{} 的 schema 不是 `{SCHEMA}`",
            metadata_path.display()
        ));
    }
    let Value::Object(mut root) = metadata else {
        return Err(format!("{} 的根节点必须是对象", metadata_path.display()));
    };

    let mut counts = Counts::default();
    for group in GROUPS {
        let entries = load_entries(&input.join(format!("{group}.jsonl")))?;
        match group {
            "characters" => counts.characters = entries.len(),
            "choices" => counts.choices = entries.len(),
            _ => counts.literals = entries.len(),
        }
        root.insert(group.to_owned(), Value::Array(entries));
    }

    let text = load_entries(&input.join("text.jsonl"))?;
    counts.text = text.len();
    root.insert("text".to_owned(), Value::Array(text));

    let mut packed = json::to_compact(&Value::Object(root));
    packed.push('\n');
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("创建 {} 失败: {error}", parent.display()))?;
    }
    fs::write(output, packed).map_err(|error| format!("写 {} 失败: {error}", output.display()))?;
    Ok(counts)
}

fn read_json(path: &Path) -> Result<Value, String> {
    let text =
        fs::read_to_string(path).map_err(|error| format!("读 {} 失败: {error}", path.display()))?;
    json::parse(&text).map_err(|error| format!("{} 不是合法 JSON: {error}", path.display()))
}

fn load_entries(path: &Path) -> Result<Vec<Value>, String> {
    let text =
        fs::read_to_string(path).map_err(|error| format!("读 {} 失败: {error}", path.display()))?;
    let mut entries = Vec::new();
    let mut keys = BTreeSet::new();
    for (index, line) in text.lines().enumerate() {
        let line_number = index + 1;
        if line.trim().is_empty() {
            continue;
        }
        let value = json::parse(line)
            .map_err(|error| format!("{}:{line_number}: 不是合法 JSON: {error}", path.display()))?;
        let Value::Object(entry) = &value else {
            return Err(format!(
                "{}:{line_number}: 每行必须是 JSON 对象",
                path.display()
            ));
        };
        let Some(key) = entry.get("key").and_then(Value::as_str) else {
            return Err(format!(
                "{}:{line_number}: 条目缺少字符串 `key`",
                path.display()
            ));
        };
        if !keys.insert(key.to_owned()) {
            return Err(format!(
                "{}:{line_number}: 重复的 key `{key}`",
                path.display()
            ));
        }
        entries.push(value);
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("yu-translate-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("metadata.json"),
            r#"{"meta":{"text_codec":"cp932"},"schema":"yuris-translate-1"}"#,
        )
        .unwrap();
        fs::write(
            dir.join("characters.jsonl"),
            "{\"key\":\"character:1\",\"display_translation\":\"惠辅\"}\n",
        )
        .unwrap();
        fs::write(
            dir.join("choices.jsonl"),
            "{\"key\":\"choice:1\",\"translation\":\"是\"}\n",
        )
        .unwrap();
        fs::write(
            dir.join("literals.jsonl"),
            "{\"key\":\"literal:1\",\"translation\":\"确认\"}\n",
        )
        .unwrap();
        fs::write(
            dir.join("text.jsonl"),
            "{\"key\":\"word:s1:pc1\",\"translation\":\"你好\"}\n{\"key\":\"word:s1:pc2\",\"translation\":\"再见\"}\n",
        )
        .unwrap();
        dir
    }

    #[test]
    fn packs_metadata_and_groups_into_one_line() {
        let input = fixture("ok");
        let output = input.join("out/translate.json");
        let counts = pack(&input, &output).unwrap();
        assert_eq!(
            counts,
            Counts {
                characters: 1,
                choices: 1,
                literals: 1,
                text: 2
            }
        );
        let packed = fs::read_to_string(&output).unwrap();
        assert!(packed.ends_with('\n'));
        assert_eq!(packed.lines().count(), 1, "输出必须是单行 JSON");
        let value = json::parse(&packed).unwrap();
        assert_eq!(
            value.get("schema").unwrap().as_str(),
            Some("yuris-translate-1")
        );
        assert_eq!(value.get("text").unwrap().as_array().unwrap().len(), 2);
        let _ = fs::remove_dir_all(&input);
    }

    #[test]
    fn rejects_duplicate_keys() {
        let input = fixture("dup");
        fs::write(
            input.join("text.jsonl"),
            "{\"key\":\"word:s1:pc1\",\"translation\":\"甲\"}\n{\"key\":\"word:s1:pc1\",\"translation\":\"乙\"}\n",
        )
        .unwrap();
        let error = pack(&input, &input.join("out/translate.json")).unwrap_err();
        assert!(error.contains("重复的 key"), "{error}");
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
