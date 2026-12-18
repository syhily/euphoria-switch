use super::*;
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
            "Collation record updated; export annotations and reload"
        );
        book.as_object_mut().unwrap().remove("revision");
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
                "{k} contract changed; confirm review first"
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
                docs.checks_fallback.as_deref(),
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
