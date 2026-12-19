use std::collections::BTreeMap;
use std::collections::HashSet;

use anyhow::Result;
use serde_json::Value;
use serde_json::json;

use crate::review::documents;
use crate::review::model::Scene;
use crate::review::storage::Store;
use crate::review::storage::read;
use crate::review::storage::save;

impl Store {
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
                                    Some("checks" | "riskChecks" | "ruleReview") => keys.contains(k),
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
        public["preferences"] = self.saved.get("preferences").cloned().unwrap_or_else(|| json!({}));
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
}
