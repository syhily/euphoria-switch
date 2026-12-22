use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::Path;

use anyhow::Result;
use serde_json::Value;
use serde_json::json;

use crate::review::corpus;
use crate::review::documents;
use crate::review::field;
use crate::review::git;
use crate::review::key;
use crate::review::model::translation;
use crate::review::parse_rows;
use crate::review::storage::optional;

pub(super) type Snapshot = BTreeMap<String, Vec<u8>>;
type MemoryRow = (String, String, Option<String>, Vec<[String; 2]>);

pub(super) fn load(
    root: &Path,
    dirs: &[&str],
    head: &str,
    base: &str,
    snapshots: &BTreeMap<String, Snapshot>,
    index: &documents::Index,
) -> Result<Value> {
    let mut entries: Vec<MemoryRow> = vec![];
    let mut positions = BTreeMap::new();
    let mut sources = BTreeSet::new();
    for dir in dirs {
        let folder = root.join(dir);
        if !folder.is_dir() {
            continue;
        }
        for file in std::fs::read_dir(folder)? {
            let path = file?.path();
            let Some(file_name) = path.file_name() else {
                continue;
            };
            let name = file_name.to_string_lossy();
            if let Some(num) = name.strip_prefix('s').and_then(|s| s.strip_suffix(".jp.jsonl"))
                && num.parse::<u32>().is_ok()
            {
                sources.insert(path);
            }
        }
    }
    for path in sources {
        let Some(file_name) = path.file_name() else {
            continue;
        };
        let name = file_name.to_string_lossy();
        let cn = field(
            parse_rows(
                &optional(&path.with_file_name(name.replace(".jp.", ".")))?.unwrap_or_default(),
                &name,
            )?,
            "translation",
        );
        let legacy = field(
            parse_rows(
                &optional(&path.with_file_name(name.replace(".jp.", ".human.")))?.unwrap_or_default(),
                &name,
            )?,
            "human",
        );
        for row in parse_rows(&std::fs::read(&path)?, &name)? {
            let k = key(&row);
            let Some(jp) = row["japanese"].as_str() else {
                continue;
            };
            let mut history = vec![];
            if let Some(text) = legacy.get(k).filter(|t| !t.is_empty()) {
                history.push(["旧人工稿".into(), text.clone()]);
            }
            positions.insert((k.to_owned(), jp.to_owned()), entries.len());
            entries.push((k.into(), jp.into(), cn.get(k).cloned(), history));
        }
    }
    let current: BTreeMap<_, _> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, (key, _, cn, _))| cn.as_deref().map(|text| (key.as_str(), (i, text))))
        .collect();
    for i in index.approved_rows(&current) {
        let (_, _, cn, history) = &mut entries[i];
        if let Some(cn) = cn.as_deref() {
            history.insert(0, ["定稿正例".into(), cn.to_owned()]);
        }
    }
    let mut args = vec!["log", "-3", "--format=%H", base, "--"];
    args.extend(dirs);
    let log = git::text(root, &args)?;
    let mut seen = BTreeSet::new();

    let mut last: Option<std::borrow::Cow<corpus::Snapshot>> = None;
    for rev in [head, base].into_iter().chain(log.lines()) {
        if !seen.insert(rev) {
            continue;
        }
        let snapshot = match snapshots.get(rev) {
            Some(files) => std::borrow::Cow::Borrowed(files),
            None => std::borrow::Cow::Owned(git::snapshot(root, rev, dirs)?),
        };
        for (path, bytes) in snapshot.iter() {
            if last.as_ref().is_some_and(|previous| previous.get(path) == Some(bytes)) {
                continue;
            }
            let Some(stem) = path.strip_suffix(".jsonl") else {
                continue;
            };
            let Some(japanese) = snapshot.get(&format!("{stem}.jp.jsonl")) else {
                continue;
            };
            let jp = field(parse_rows(japanese, path)?, "japanese");
            for row in parse_rows(bytes, path)? {
                let k = key(&row);
                let (Some(source), Some(text)) = (jp.get(k), translation(&row)) else {
                    continue;
                };
                if text.is_empty() || source.is_empty() {
                    continue;
                }
                let i = *positions.entry((k.to_owned(), source.clone())).or_insert_with(|| {
                    entries.push((k.into(), source.clone(), None, vec![]));
                    entries.len() - 1
                });
                let history = &mut entries[i].3;
                if !history
                    .iter()
                    .any(|[label, cn]| label.starts_with("Git ") && cn == text)
                {
                    history.push([format!("Git {}", &rev[..9]), text.into()]);
                }
            }
        }
        last = Some(snapshot);
    }
    Ok(json!(entries))
}
