use crate::review::{field, key, parse_rows};
use anyhow::{ensure, Context, Result};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Default, serde::Serialize, serde::Deserialize, PartialEq)]
pub(crate) struct Bindings {
    prefixes: BTreeMap<String, String>,
    marks: Vec<String>,
    sites: BTreeMap<String, Vec<String>>,
    pub registered: BTreeMap<String, String>,
    pub choices: Vec<Vec<String>>,
}
impl Bindings {
    pub fn load(dir: &Path) -> Result<Self> {
        let mut result = Self::default();
        let read = |name: &str, suffix: &str| -> Result<Vec<Value>> {
            let file = dir.join(name).join(format!("{name}{suffix}.jsonl"));
            if !file.exists() {
                return Ok(vec![]);
            }
            parse_rows(&fs::read(&file)?, &file.display().to_string())
        };
        let literals = read("literals", ".jp")?;
        let choices = read("choices", ".jp")?;
        let mut groups = BTreeMap::<(u64, &str), Vec<String>>::new();
        for choice in &choices {
            if let (Some(sid), Some(text)) = (choice["script_id"].as_u64(), choice["text"].as_str())
            {
                if !text.is_empty() && !text.chars().all(|c| c == '…') {
                    groups
                        .entry((sid, text))
                        .or_default()
                        .push(key(choice).into());
                }
            }
        }
        for row in &literals {
            if let (Some(sid), Some(text)) = (row["script_id"].as_u64(), row["text"].as_str()) {
                if let Some(group) = groups.get_mut(&(sid, text)) {
                    group.push(key(row).into());
                }
            }
        }
        for (_, group) in groups {
            ensure!(
                group.iter().any(|k| k.starts_with("literal:")),
                "option missing same-scene source match point {}",
                group[0]
            );
            result.choices.push(group);
        }
        let path = dir.join("metadata.json");
        if !path.is_file() {
            return Ok(result);
        }
        let meta: Value = serde_json::from_slice(&fs::read(path)?)?;
        let profile = &meta["meta"]["text_pipeline"];
        let Some(marks) = profile["mark_map"].as_object() else {
            return Ok(result);
        };
        result.marks = marks.keys().cloned().collect();
        for (site, mark) in profile["mark_sites"].as_object().into_iter().flatten() {
            let expected = marks
                .get(mark.as_str().context("invalid mark")?)
                .and_then(Value::as_str)
                .context("missing mark mapping")?;
            result.registered.insert(site.clone(), expected.into());
        }
        let jp = field(literals, "text");
        for row in read("characters", "")? {
            let (Some(src), Some(target)) =
                (row["match"].as_str(), row["match_translation"].as_str())
            else {
                continue;
            };
            if src.is_empty() || target.is_empty() {
                continue;
            }
            for (from, to) in marks {
                let to = to.as_str().context("invalid mark mapping")?;
                result
                    .prefixes
                    .insert(format!("{src}{from}"), format!("{target}{to}"));
            }
            if let (Some(sid), Some(pc)) = (row["script_id"].as_u64(), row["pc"].as_u64()) {
                for (window, col) in [(1, "match_translation"), (2, "name_translation")] {
                    let site = format!("literal:s{sid}:pc{pc}:w{window}:s0");
                    if jp.contains_key(&site) {
                        if window == 1 {
                            result
                                .sites
                                .entry(src.into())
                                .or_default()
                                .push(site.clone());
                        }
                        result.registered.insert(
                            site,
                            row[col]
                                .as_str()
                                .context("missing name-tag translation")?
                                .into(),
                        );
                    }
                }
            }
        }
        Ok(result)
    }
    fn prefix<'a>(&self, jp: &'a str) -> Option<(&'a str, &'a str)> {
        self.marks
            .iter()
            .filter_map(|m| jp.find(m).map(|i| (i, m.len())))
            .min_by_key(|&(i, n)| (i, std::cmp::Reverse(n)))
            .map(|(i, n)| (&jp[..i], &jp[i..i + n]))
    }
    pub fn sites(&self, jp: &str) -> &[String] {
        self.prefix(jp)
            .and_then(|(name, _)| self.sites.get(name))
            .map_or(&[], Vec::as_slice)
    }
    pub fn mismatches(&self, choices: &[Value], literals: &[Value]) -> Vec<&Vec<String>> {
        let values: BTreeMap<_, _> = choices
            .iter()
            .chain(literals)
            .filter_map(|r| Some((key(r), r["translation"].as_str()?)))
            .collect();
        self.choices
            .iter()
            .filter(|g| {
                !values.contains_key(g[0].as_str())
                    || g.iter()
                        .any(|k| values.get(k.as_str()) != values.get(g[0].as_str()))
            })
            .collect()
    }
    pub fn expected(&self, key: &str, jp: &str) -> Option<&str> {
        if key.starts_with("word:") {
            let (name, mark) = self.prefix(jp)?;
            self.prefixes
                .get(&jp[..name.len() + mark.len()])
                .map(String::as_str)
        } else {
            self.registered.get(key).map(String::as_str)
        }
    }
    pub fn violation(&self, key: &str, jp: &str, text: &str) -> Option<&'static str> {
        let target = self.expected(key, jp)?;
        if key.starts_with("word:") {
            (!text.starts_with(target)).then_some("speaker_prefix")
        } else {
            (text != target).then_some("registration")
        }
    }
}
