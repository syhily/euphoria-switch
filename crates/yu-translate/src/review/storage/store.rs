use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::Context;
use anyhow::Result;
use anyhow::ensure;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::Value;
use serde_json::json;

use crate::review::Options;
use crate::review::SCENES;
use crate::review::hash;
use crate::review::model::Choices;
use crate::review::model::Scene;
use crate::review::storage::canonical;
use crate::review::storage::local;
use crate::review::storage::optional;
use crate::review::storage::read;
use crate::review::storage::save;
use crate::review::storage::signature;

pub struct Store {
    pub(crate) path: PathBuf,
    pub(crate) book: PathBuf,
    pub(crate) saved: Value,
    pub(crate) scope: Value,
    pub(crate) baseline: Value,
    pub applied: Choices,
    pub revision: u64,
    pub(crate) signatures: BTreeMap<String, String>,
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
    pub(crate) fn notebook(&self) -> Result<Value> {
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
    pub(crate) fn save_book(&self, p: &Value) -> Result<Value> {
        let mut book = self.notebook()?;
        ensure!(
            p["revision"] == book["revision"],
            "Collation record updated; export annotations and reload"
        );
        if let Some(obj) = book.as_object_mut() {
            obj.remove("revision");
        }
        for k in ["notes", "approved", "accepted"] {
            if let Some(data) = p.get(k) {
                ensure!(data.is_object(), "invalid collation record format");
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
    pub(crate) fn original(&mut self, id: &str, path: &str, bytes: Option<Vec<u8>>) -> Result<Option<Vec<u8>>> {
        let f = &self.saved["files"][path];
        if f.is_object() && f["digest"] == json!(bytes.as_deref().map(hash)) {
            self.applied
                .insert(id.into(), serde_json::from_value(f["choices"].clone())?);
            return Ok(f["bytes"].as_str().map(|s| STANDARD.decode(s)).transpose()?);
        }
        Ok(bytes)
    }
    pub fn record(&mut self, s: &Scene) -> Result<()> {
        for key in s.pairs.keys() {
            let (a, b) = s.pair(key)?;
            let offer = s.offers.as_ref().and_then(|m| m.get(key));
            let item = signature(key, a, b, s.jp.get(key).map(String::as_str), offer.map(|o| &o.detail));
            self.signatures
                .insert(key.clone(), hash(item.as_bytes())[..24].to_owned());
        }
        Ok(())
    }
    pub(crate) fn verify_reviewed(&self, choices: &Choices) -> Result<()> {
        for k in choices.values().flat_map(|group| group.keys()) {
            ensure!(
                self.saved["state"]["ruleReview"][k].is_null(),
                "{k} contract changed; confirm review first"
            );
        }
        Ok(())
    }
    pub fn save(&mut self, head: &str, scenes: &BTreeMap<String, Scene>, state: Option<&Value>) -> Result<()> {
        let mut saved = read(&self.path)?;
        ensure!(
            saved["revision"].as_u64().unwrap_or(0) == self.revision,
            "Another session updated work progress; regenerate the page"
        );
        if let Some(p) = state {
            ensure!(
                p["state"].is_object() && p["preferences"].is_object(),
                "invalid progress format"
            );
            saved["state"] = p["state"].clone();
            saved["preferences"] = p["preferences"].clone();
        } else {
            saved["state"] = self.saved["state"].clone();
        }
        saved["baseline"] = self.baseline.clone();
        let mut files = json!({});
        for (id, c) in &self.applied {
            let scene = scenes.get(id).context("unknown scene")?;
            files[&scene.path] =
                json!({"choices":c,"digest":scene.digest,"bytes":scene.original.as_ref().map(|v|STANDARD.encode(v))});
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
