use super::model::{Choices, Scene};
use super::*;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::Path;

// Legacy signatures use sorted JSON with Python's default separators and ASCII escaping.
pub fn canonical(value: &Value, ascii: bool) -> String {
    fn append(v: &Value, s: &mut String, ascii: bool) {
        use std::fmt::Write;
        match v {
            Value::Object(map) => {
                s.push('{');
                for (i, (k, v)) in map.iter().enumerate() {
                    if i > 0 {
                        s.push_str(", ");
                    }
                    append(&json!(k), s, ascii);
                    s.push_str(": ");
                    append(v, s, ascii);
                }
                s.push('}');
            }
            Value::Array(arr) => {
                s.push('[');
                for (i, v) in arr.iter().enumerate() {
                    if i > 0 {
                        s.push_str(", ");
                    }
                    append(v, s, ascii);
                }
                s.push(']');
            }
            _ => {
                let raw = v.to_string();
                if ascii {
                    for c in raw.encode_utf16() {
                        if c >= 127 {
                            write!(s, "\\u{c:04x}").unwrap();
                        } else {
                            s.push(c as u8 as char);
                        }
                    }
                } else {
                    s.push_str(&raw);
                }
            }
        }
    }
    let mut out = String::new();
    append(value, &mut out, ascii);
    out
}
/// The signature of a reviewed entry: byte for byte what `canonical` gives for
/// `[{"key","before","after"}, japanese, proposal?]`, written without cloning the rows.
pub(super) fn signature(
    key: &str,
    before: Option<&Value>,
    after: Option<&Value>,
    japanese: Option<&str>,
    offer: Option<&Value>,
) -> String {
    let null = Value::Null;
    let mut out = String::with_capacity(1024);
    out.push_str("[{\"after\": ");
    write_ascii(after.unwrap_or(&null), &mut out);
    out.push_str(", \"before\": ");
    write_ascii(before.unwrap_or(&null), &mut out);
    out.push_str(", \"key\": ");
    text(key, &mut out);
    out.push_str("}, ");
    match japanese {
        Some(jp) => text(jp, &mut out),
        None => out.push_str("null"),
    }
    if let Some(detail) = offer {
        out.push_str(", ");
        write_ascii(detail, &mut out);
    }
    out.push(']');
    out
}

fn write_ascii(value: &Value, out: &mut String) {
    use std::fmt::Write;
    match value {
        Value::Object(map) => {
            out.push('{');
            for (i, (k, v)) in map.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                text(k, out);
                out.push_str(": ");
                write_ascii(v, out);
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for (i, v) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_ascii(v, out);
            }
            out.push(']');
        }
        Value::String(text) => self::text(text, out),
        other => {
            let _ = write!(out, "{other}");
        }
    }
}

/// A JSON string literal as the legacy signatures spell it: serde's escapes for `"`, `\` and
/// control characters, and every scalar value from U+007F up as UTF-16 `\uXXXX`.
fn text(text: &str, out: &mut String) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut units = [0u16; 2];
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{09}' => out.push_str("\\t"),
            '\u{0A}' => out.push_str("\\n"),
            '\u{0C}' => out.push_str("\\f"),
            '\u{0D}' => out.push_str("\\r"),
            c if (c as u32) < 0x20 => {
                out.push_str("\\u00");
                let c = c as u8;
                out.push(HEX[(c >> 4) as usize] as char);
                out.push(HEX[(c & 15) as usize] as char);
            }
            c if (c as u32) < 0x7f => out.push(c),
            c => {
                for unit in c.encode_utf16(&mut units) {
                    out.push_str("\\u");
                    for shift in [12, 8, 4, 0] {
                        out.push(HEX[((*unit >> shift) & 15) as usize] as char);
                    }
                }
            }
        }
    }
    out.push('"');
}

pub fn serialize(rows: &[Value]) -> Vec<u8> {
    let mut s = String::new();
    for row in rows {
        s.push_str(&canonical(row, false));
        s.push('\n');
    }
    s.into_bytes()
}
pub fn optional(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
pub fn write(path: &Path, data: Option<&[u8]>) -> Result<()> {
    let Some(bytes) = data else {
        if path.exists() {
            fs::remove_file(path)?;
        }
        return Ok(());
    };
    let parent = path.parent().context("无效输出路径")?;
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    if let Ok(meta) = path.metadata() {
        file.as_file().set_permissions(meta.permissions())?;
    }
    file.write_all(bytes)?;
    file.persist(path)?;
    Ok(())
}
fn save(path: &Path, data: &Value, always: bool) -> Result<()> {
    if path.exists() {
        let folder = path.parent().unwrap().join("backups");
        fs::create_dir_all(&folder)?;
        let prefix = format!("{}-", path.file_stem().unwrap().to_string_lossy());
        let mut files: Vec<_> = fs::read_dir(&folder)?
            .filter_map(|f| f.ok())
            .map(|f| f.path())
            .filter(|f| {
                f.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with(&prefix)
            })
            .collect();
        files.sort();
        if always
            || files
                .last()
                .and_then(|p| p.metadata().ok()?.modified().ok()?.elapsed().ok())
                .is_none_or(|v| v.as_secs() >= 600)
        {
            fs::copy(
                path,
                folder.join(format!(
                    "{prefix}{}.json",
                    time::OffsetDateTime::now_utc().unix_timestamp_nanos()
                )),
            )?;
            for file in files.iter().rev().skip(19) {
                fs::remove_file(file)?;
            }
        }
    }
    write(path, Some(&serde_json::to_vec(data)?))
}
fn read(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(
        &optional(path)?.unwrap_or_else(|| b"{}".to_vec()),
    )?)
}
fn local(root: &Path, name: &str) -> Result<PathBuf> {
    let p = root.join(".translation-review").join(name);
    let old = root.join("target/review").join(name);
    if !p.exists() && old.is_file() {
        save(&p, &read(&old)?, false)?;
    }
    Ok(p)
}

pub struct Store {
    path: PathBuf,
    book: PathBuf,
    saved: Value,
    scope: Value,
    baseline: Value,
    pub applied: Choices,
    pub revision: u64,
    signatures: BTreeMap<String, String>,
}
impl Store {
    pub fn load(opt: &Options, head: &str) -> Result<Self> {
        let mut paths = opt.paths.clone();
        paths.sort();
        let scope = opt.pr.as_ref().map_or_else(
            || json!([opt.base, paths]),
            |p| {
                json!([
                    p.info["url"],
                    p.info["number"],
                    p.info["baseRefName"],
                    p.info["repository"],
                    p.branch,
                    opt.target.session(),
                    paths
                ])
            },
        );
        let name = hash(canonical(&scope, true).as_bytes());
        let path = local(&opt.project, &format!("sessions/{}.json", &name[..24]))?;
        let book = if opt.pr.is_some() {
            local(&opt.project, &format!("notebooks/{}.json", &name[..24]))?
        } else {
            local(&opt.project, "translation-notebook.json")?
        };
        let revision_scope = json!([head, opt.pr.as_ref().map(|p| &p.info["headRefOid"])]);
        let mut saved = read(&path)?;
        if saved["head"] != head || opt.pr.is_some() && saved["scope"] != revision_scope {
            saved["files"] = json!({});
        }
        let revision = saved["revision"].as_u64().unwrap_or(0);
        Ok(Self {
            path,
            book,
            saved,
            scope: revision_scope,
            baseline: Value::Null,
            revision,
            applied: Choices::new(),
            signatures: BTreeMap::new(),
        })
    }
    pub fn notebook(&self) -> Result<Value> {
        let data = optional(&self.book)?.unwrap_or_else(|| b"{}".to_vec());
        let mut book: Value = serde_json::from_slice(&data)?;
        for k in ["notes", "approved", "accepted"] {
            if book[k].is_null() {
                book[k] = json!({});
            }
        }
        book["revision"] = json!(hash(&data));
        Ok(book)
    }
    pub fn save_book(&self, p: &Value) -> Result<Value> {
        let mut book = self.notebook()?;
        ensure!(
            p["revision"] == book["revision"],
            "校勘记录已更新，请导出批注后重新载入"
        );
        book.as_object_mut().unwrap().remove("revision");
        for k in ["notes", "approved", "accepted"] {
            if let Some(data) = p.get(k) {
                ensure!(data.is_object(), "校勘记录格式无效");
                book[k] = data.clone();
            }
        }
        save(&self.book, &book, true)?;
        Ok(json!({"revision":self.notebook()?["revision"]}))
    }
    pub fn moved(&mut self, head: &str) {
        if let Some(first) = self.scope.get_mut(0) {
            *first = json!(head);
        }
    }
    pub fn paths(&self) -> Vec<String> {
        self.saved["files"]
            .as_object()
            .into_iter()
            .flat_map(|files| files.keys())
            .filter(|s| s.starts_with(&format!("{SCENES}/")))
            .cloned()
            .collect()
    }
    pub fn original(
        &mut self,
        id: &str,
        path: &str,
        bytes: Option<Vec<u8>>,
    ) -> Result<Option<Vec<u8>>> {
        let f = &self.saved["files"][path];
        if f.is_object() && f["digest"] == json!(bytes.as_deref().map(hash)) {
            self.applied
                .insert(id.into(), serde_json::from_value(f["choices"].clone())?);
            return Ok(f["bytes"]
                .as_str()
                .map(|s| STANDARD.decode(s))
                .transpose()?);
        }
        Ok(bytes)
    }
    pub fn record(&mut self, s: &Scene) -> Result<()> {
        for key in s.pairs.keys() {
            let (a, b) = s.pair(key)?;
            let offer = s.offers.as_ref().and_then(|m| m.get(key));
            let item = signature(
                key,
                a,
                b,
                s.jp.get(key).map(String::as_str),
                offer.map(|o| &o.detail),
            );
            self.signatures
                .insert(key.clone(), hash(item.as_bytes())[..24].to_owned());
        }
        Ok(())
    }
    pub fn verify_reviewed(&self, choices: &Choices) -> Result<()> {
        for k in choices.values().flat_map(|group| group.keys()) {
            ensure!(
                self.saved["state"]["ruleReview"][k].is_null(),
                "{k} 规范已变更，请先确认复核"
            );
        }
        Ok(())
    }
    pub fn restore(
        &mut self,
        public: &mut Value,
        docs: &documents::Index,
        scenes: &BTreeMap<String, Scene>,
    ) -> Result<()> {
        let mut state = self.saved["state"].clone();
        if !state.is_object() {
            state = json!({});
        }
        let stale: HashSet<_> = self.saved["signatures"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(k, v)| self.signatures.get(*k).map(String::as_str) != v.as_str())
            .map(|(k, _)| k.as_str())
            .collect();
        let mut invalid = BTreeMap::new();
        for k in [
            "reviewId",
            "revision",
            "notes",
            "accepted",
            "approved",
            "bookError",
            "syncRevision",
        ] {
            state.as_object_mut().unwrap().remove(k);
        }
        if let Some(groups) = state.get_mut("choices").and_then(Value::as_object_mut) {
            groups.retain(|_, choices| {
                let Some(map) = choices.as_object_mut() else {
                    return false;
                };
                map.retain(|k, _| {
                    let ok = self.signatures.contains_key(k) && !stale.contains(k.as_str());
                    if !ok {
                        invalid.insert(k.clone(), ());
                    }
                    ok
                });
                !map.is_empty()
            });
        }
        for group in [
            "flags",
            "deferred",
            "provenance",
            "checks",
            "locks",
            "riskChecks",
            "ruleReview",
            "versions",
            "drafts",
            "issueStates",
        ] {
            if let Some(map) = state.get_mut(group).and_then(Value::as_object_mut) {
                map.retain(|k, _| {
                    let key = match group {
                        "drafts" => k
                            .strip_prefix("note:")
                            .unwrap_or_else(|| k.rsplit_once(':').map_or(k.as_str(), |p| p.0)),
                        "issueStates" => k
                            .splitn(3, ':')
                            .nth(2)
                            .and_then(|s| s.rsplit_once(':'))
                            .map_or(k.as_str(), |p| p.0),
                        _ => k,
                    };
                    if stale.contains(key) {
                        if group == "drafts" {
                            invalid.insert(key.to_owned(), ());
                        }
                        false
                    } else {
                        true
                    }
                });
            }
        }
        let applied = json!(self.applied);
        if !stale.is_empty() || state["applied"] != applied {
            let affected: HashSet<_> = stale.iter().filter_map(|k| k.split(':').nth(1)).collect();
            for group in ["finished", "blockReviews"] {
                if let Some(map) = state.get_mut(group).and_then(Value::as_object_mut) {
                    map.retain(|k, _| !affected.contains(k.split(':').next().unwrap_or("")));
                }
            }
            for stack in ["past", "future"] {
                if let Some(history) = state.get_mut(stack).and_then(Value::as_array_mut) {
                    history.retain(|a| {
                        a["disk"] != true
                            && a["changes"].as_array().is_some_and(|changes| {
                                changes.iter().all(|p| {
                                    matches!(p[0].as_str(), Some("choices" | "checks" | "flags"))
                                        && !stale.contains(p[1].as_str().unwrap_or(""))
                                })
                            })
                    });
                }
            }
        }
        self.baseline = docs.baseline();
        if self.saved["baseline"].is_object() && self.saved["baseline"] != self.baseline {
            let old = documents::Index::previous(
                &self.saved["baseline"],
                scenes.contains_key("choices"),
            )?;
            let mut affected = HashSet::new();
            let mut keys = HashSet::new();
            for scene in scenes.values() {
                for (key, delta) in docs.changes(&old, scene, &state) {
                    if stale.contains(key.as_str()) || self.saved["signatures"][&key].is_null() {
                        continue;
                    }
                    affected.insert(scene.id.as_str());
                    state["ruleReview"][&key] = delta;
                    for group in ["checks", "riskChecks"] {
                        if let Some(map) = state[group].as_object_mut() {
                            map.remove(&key);
                        }
                    }
                    keys.insert(key);
                }
            }
            if !keys.is_empty() {
                let invalid_issue = |id: &str| {
                    id.splitn(3, ':')
                        .nth(2)
                        .and_then(|s| s.rsplit_once(':'))
                        .is_some_and(|(key, _)| keys.contains(key))
                };
                if let Some(map) = state["issueStates"].as_object_mut() {
                    map.retain(|id, _| !invalid_issue(id));
                }
                for group in ["finished", "blockReviews"] {
                    if let Some(map) = state[group].as_object_mut() {
                        map.retain(|k, _| !affected.contains(k.split(':').next().unwrap_or("")));
                    }
                }
                for stack in ["past", "future"] {
                    if let Some(list) = state[stack].as_array_mut() {
                        list.retain(|action| {
                            !action["changes"].as_array().into_iter().flatten().any(|p| {
                                let k = p[1].as_str().unwrap_or("");
                                match p[0].as_str() {
                                    Some("checks" | "riskChecks" | "ruleReview") => {
                                        keys.contains(k)
                                    }
                                    Some("issueStates") => invalid_issue(k),
                                    Some("finished" | "blockReviews") => {
                                        affected.contains(k.split(':').next().unwrap_or(""))
                                    }
                                    _ => false,
                                }
                            })
                        });
                    }
                }
            }
        }
        state["applied"] = applied;
        self.saved["state"] = state.clone();
        public["resume"] = state;
        public["preferences"] = self
            .saved
            .get("preferences")
            .cloned()
            .unwrap_or_else(|| json!({}));
        public["stale"] = json!(invalid.into_keys().collect::<Vec<_>>());
        public["sessionRevision"] = json!(self.revision);
        public["notebook"] = self.notebook()?;
        Ok(())
    }
    pub fn consume_committed(
        &mut self,
        committed: &std::collections::BTreeSet<String>,
        head: &str,
        pr_head: Option<&str>,
    ) -> Result<()> {
        if committed.is_empty() || !self.path.exists() {
            return Ok(());
        }
        let mut saved = read(&self.path)?;
        if let Some(state) = saved.get_mut("state").and_then(Value::as_object_mut) {
            if let Some(groups) = state.get_mut("choices").and_then(Value::as_object_mut) {
                groups.retain(|_, choices| {
                    let Some(map) = choices.as_object_mut() else {
                        return false;
                    };
                    map.retain(|k, _| !committed.contains(k));
                    !map.is_empty()
                });
            }
            for group in ["provenance", "deferred", "ruleReview", "drafts"] {
                if let Some(map) = state.get_mut(group).and_then(Value::as_object_mut) {
                    map.retain(|k, _| {
                        let key = if group == "drafts" {
                            k.strip_prefix("note:")
                                .unwrap_or_else(|| k.rsplit_once(':').map_or(k.as_str(), |p| p.0))
                        } else {
                            k.as_str()
                        };
                        !committed.contains(key)
                    });
                }
            }
            for stack in ["past", "future"] {
                if let Some(list) = state.get_mut(stack).and_then(Value::as_array_mut) {
                    list.retain(|action| {
                        action["disk"] != true
                            && !action["changes"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .any(|p| p[1].as_str().is_some_and(|k| committed.contains(k)))
                    });
                }
            }
            state.insert("applied".into(), json!({}));
        }
        if let Some(sigs) = saved.get_mut("signatures").and_then(Value::as_object_mut) {
            sigs.retain(|k, _| !committed.contains(k));
        }
        saved["files"] = json!({});
        saved["head"] = json!(head);
        saved["scope"] = json!([head, pr_head]);
        saved["revision"] = json!(self.revision + 1);
        save(&self.path, &saved, false)?;
        self.saved = saved;
        self.revision += 1;
        Ok(())
    }
    pub fn save(
        &mut self,
        head: &str,
        scenes: &BTreeMap<String, Scene>,
        state: Option<&Value>,
    ) -> Result<()> {
        let mut saved = read(&self.path)?;
        ensure!(
            saved["revision"].as_u64().unwrap_or(0) == self.revision,
            "另一会话已更新工作进度，请重新生成页面"
        );
        if let Some(p) = state {
            ensure!(
                p["state"].is_object() && p["preferences"].is_object(),
                "进度格式无效"
            );
            saved["state"] = p["state"].clone();
            saved["preferences"] = p["preferences"].clone();
        } else {
            saved["state"] = self.saved["state"].clone();
        }
        saved["baseline"] = self.baseline.clone();
        let mut files = json!({});
        for (id, c) in &self.applied {
            let scene = scenes.get(id).context("未知场景")?;
            files[&scene.path] = json!({"choices":c,"digest":scene.digest,"bytes":scene.original.as_ref().map(|v|STANDARD.encode(v))});
        }
        saved["files"] = files;
        saved["head"] = json!(head);
        saved["scope"] = self.scope.clone();
        saved["revision"] = json!(self.revision + 1);
        saved["signatures"] = json!(self.signatures);
        save(&self.path, &saved, false)?;
        self.saved = saved;
        self.revision += 1;
        Ok(())
    }
}
