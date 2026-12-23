mod merge;
use std::collections::BTreeMap;
use std::collections::BTreeSet;

use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use anyhow::ensure;
use serde_json::Value;
use serde_json::json;

use crate::review::git;
use crate::review::hash;
use crate::review::model::Base;
use crate::review::model::Choice;
use crate::review::model::Choices;
use crate::review::model::Scene;
use crate::review::model::translation;
use crate::review::progress;
use crate::review::proposals;
use crate::review::proposals::Target;
use crate::review::storage;
use crate::review::storage::optional;
use crate::review::workflow::Review;
use crate::review::workflow::Update;
use crate::review::workflow::safe_path;

impl Review {
    pub(crate) fn stale_reason(&self, deep: bool) -> Result<Option<String>> {
        let now = git::head(&self.opt.root)?;
        if now != self.head && git::touched_review(&self.opt.root, &self.head, &now)? {
            return Ok(Some("HEAD changed and involves manuscript or contract".into()));
        }
        if self.docs.files_changed(&self.opt.root)? {
            return Ok(Some("contracts, character tables, or bindings were updated".into()));
        }
        if deep {
            for scene in self.scenes.values() {
                let bytes = optional(&safe_path(&self.opt.root, &scene.path)?)?;
                if bytes.as_deref().map(hash) != scene.digest {
                    return Ok(Some(format!("{} changed after generation", scene.path)));
                }
            }
        }
        Ok(None)
    }
    pub(crate) fn adopt_head(&mut self) -> Result<()> {
        let now = git::head(&self.opt.root)?;
        if now != self.head {
            let previous = std::mem::replace(&mut self.head, now.clone());
            if self.opt.pr.is_none() && self.base == previous {
                self.base.clone_from(&now);
            }
            self.store.moved(&now);
        }
        Ok(())
    }
    pub(crate) fn sync_head(&mut self) -> Result<()> {
        if let Some(reason) = self.stale_reason(false)? {
            bail!("{reason}; the page will refresh automatically");
        }
        self.adopt_head()
    }
    pub(crate) fn refresh_if_stale(&mut self) -> Result<bool> {
        if self.stale_reason(true)?.is_some() {
            self.rebuild(false)?;
            return Ok(true);
        }
        self.adopt_head()?;
        Ok(false)
    }
    pub(crate) fn rebuild(&mut self, fetch_pr: bool) -> Result<()> {
        progress::begin("refresh");
        let mut opt = self.opt.clone();
        if fetch_pr && opt.pr.is_some() {
            progress::stage("reading latest PR state");
            proposals::refresh(&mut opt)?;
        }
        *self = Self::build(opt, None)?;
        Ok(())
    }
    pub(crate) fn scene(&self, sid: &str) -> Result<&Scene> {
        self.scenes.get(sid).with_context(|| format!("unknown scene {sid}"))
    }
    pub(crate) fn check(&self, p: &Value) -> Result<Value> {
        let scene = self.scene(p["scene"].as_str().context("missing scene")?)?;
        let k = p["key"].as_str().context("missing entry")?;
        let before = scene.pair(k)?.0.and_then(translation);
        let text = p["text"].as_str().context("missing translation")?;
        Ok(json ! ({ "cards" : self . docs . cards (scene , k , before , Some (text) , false) }))
    }
    pub(crate) fn apply(&mut self, choices: Choices, save: bool) -> Result<Value> {
        if save {
            self.sync_head()?;
            if self.opt.pr.is_some() {
                self.effective(choices.clone(), false, Target::Local)?;
            }
            self.check_groups(&choices, false, Target::Local)?;
            for (sid, group) in &choices {
                let scene = self.scene(sid)?;
                for (k, choice) in group {
                    let jp = scene.jp.get(k).map_or("", String::as_str);
                    if self.docs.contract.bindings.expected(k, jp).is_some() {
                        let row = scene.resolve(k, choice)?.context("missing name tag")?;
                        ensure!(
                            self.docs
                                .contract
                                .bindings
                                .violation(k, jp, translation(&row).unwrap_or(""))
                                .is_none(),
                            "{k} name tag mismatch"
                        );
                    }
                }
            }
        }
        let ids: BTreeSet<_> = choices.keys().chain(self.store.applied.keys()).cloned().collect();
        let mut updates = vec![];
        for id in ids {
            let scene = self.scene(&id)?;
            let (path, before) = self.snapshot(scene)?;
            let rows = scene.merged(choices.get(&id).unwrap_or(&BTreeMap::new()), false)?;
            let after = if rows == scene.work {
                scene.original.clone()
            } else if rows.is_empty() && scene.base.is_empty() {
                None
            } else {
                Some(storage::serialize(&rows))
            };
            updates.push(Update {
                id,
                path,
                before,
                after,
            });
        }
        let count: usize = choices.values().map(BTreeMap::len).sum();
        let previous = std::mem::replace(&mut self.store.applied, choices);
        let mut written = 0;
        let result = (|| -> Result<()> {
            for item in &updates {
                if item.after != item.before {
                    storage::write(&item.path, item.after.as_deref())?;
                }
                if let Some(scene) = self.scenes.get_mut(&item.id) {
                    scene.digest = item.after.as_deref().map(hash);
                }
                written += 1;
            }
            if save {
                self.store.save(&self.head, &self.scenes, None)?;
            }
            Ok(())
        })();
        if let Err(error) = result {
            self.store.applied = previous;
            for item in updates[..written].iter().rev() {
                if item.after != item.before {
                    storage::write(&item.path, item.before.as_deref())?;
                }
                if let Some(scene) = self.scenes.get_mut(&item.id) {
                    scene.digest = item.before.as_deref().map(hash);
                }
            }
            return Err(error);
        }
        Ok(json ! ({ "applied" : count , "scenes" : updates . len () , "revision" : self . store . revision }))
    }
    pub(crate) fn finish(&mut self, p: &Value, mut choices: Choices) -> Result<Value> {
        self.sync_head()?;
        ensure!(
            self.opt.pr.is_none() && self.head == self.base,
            "keeping original locally only applies to HEAD base"
        );
        let sid = p["scene"].as_str().context("missing scene")?;
        let scene = self.scene(sid)?;
        let selected = choices.remove(sid).context("missing choice")?;
        ensure!(
            !selected.is_empty() && selected.values().all(|c| matches!(c, Choice::Pick(Base::Old))),
            "select existing manuscript for all entries first"
        );
        for key in scene.pairs.keys() {
            let (a, b) = scene.pair(key)?;
            ensure!(
                a.and_then(translation) == b.and_then(translation) || selected.contains_key(key),
                "scene still has pending review entries"
            );
        }
        ensure!(
            scene.merged(&selected, true)? == scene.head,
            "selection differs from HEAD"
        );
        ensure!(
            git::bytes(&self.opt.root, &["diff", "--cached", "--name-only", "--", &scene.path])?.is_empty(),
            "scene has staged changes"
        );
        let mut merged = self.store.applied.clone();
        merged.insert(sid.into(), selected);
        let mut result = self.apply(merged, true)?;
        result["choices"] = json!(self.store.applied);
        Ok(result)
    }
}
