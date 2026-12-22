use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::PathBuf;

use anyhow::Context;
use anyhow::Result;
use anyhow::ensure;

use crate::review::SCENES;
use crate::review::field;
use crate::review::git;
use crate::review::hash;
use crate::review::key;
use crate::review::model::Choices;
use crate::review::model::Scene;
use crate::review::model::translation;
use crate::review::parse_rows;
use crate::review::proposals::Target;
use crate::review::storage;
use crate::review::storage::optional;
use crate::review::workflow::Review;
use crate::review::workflow::safe_path;

impl Review {
    pub(crate) fn snapshot(&self, scene: &Scene) -> Result<(PathBuf, Option<Vec<u8>>)> {
        let path = safe_path(&self.opt.root, &scene.path)?;
        let bytes = optional(&path)?;
        ensure!(
            bytes.as_deref().map(hash) == scene.digest,
            "{} changed after generation; regenerate the review page",
            scene.path
        );
        Ok((path, bytes))
    }
    pub fn check_replays(&self, choices: &Choices) -> Result<()> {
        self.check_groups(choices, true, self.opt.target)
    }
    pub(crate) fn check_groups(&self, choices: &Choices, committing: bool, target: Target) -> Result<()> {
        fn owner(k: &str) -> Option<&str> {
            match k.split(':').next()? {
                "choice" => Some("choices"),
                "literal" => Some("literals"),
                _ => k.split(':').nth(1),
            }
        }
        for (landing, origins) in &self.docs.catalog.landings {
            let sid = owner(landing).context("missing cross-entry scene number")?;
            let Some(group) = choices.get(sid) else {
                continue;
            };
            if !group.contains_key(landing) && !origins.iter().any(|(k, _)| group.contains_key(k)) {
                continue;
            }
            let scene = self.scene(sid)?;
            let rows = if committing {
                Self::merged_target(scene, group, target)?
            } else {
                scene.merged(group, false)?
            };
            let get = |k: &str| {
                rows.iter()
                    .find(|r| key(r) == k)
                    .with_context(|| format!("cross-entry translation missing {k}"))
            };
            let row = get(landing)?;
            for (k, _) in origins {
                ensure!(
                    row["line"].is_u64() && row["line"] == get(k)?["line"],
                    "{k} → {landing} cross-entry line numbers differ"
                );
            }
            self.docs.catalog.enforce(
                landing,
                scene.jp.get(landing).map_or("", String::as_str),
                translation(row).unwrap_or_default(),
            )?;
        }
        let mut cache = BTreeMap::new();
        for link in self.docs.links.iter().filter(|g| g.exact) {
            let selected = |k: &str| choices.get(owner(k)?).and_then(|c| c.get(k));
            let aux = link.doc.starts_with("choice:");
            if !committing && !aux && self.opt.pr.is_none() {
                continue;
            }
            if !link.keys.iter().any(|k| {
                selected(k).is_some()
                    || !committing
                        && self
                            .store
                            .applied
                            .get(owner(k).unwrap_or(""))
                            .is_some_and(|m| m.contains_key(k))
            }) {
                continue;
            }
            let mut texts = BTreeSet::new();
            for k in &link.keys {
                let sid = owner(k).context("missing scene number")?;
                let text = if let Some(choice) = selected(k) {
                    self.scene(sid)?
                        .resolve(k, choice)?
                        .as_ref()
                        .and_then(translation)
                        .map(str::to_owned)
                } else if let Some(scene) = self.scenes.get(sid) {
                    if aux || self.opt.pr.is_some() {
                        self.snapshot(scene)?;
                    }
                    let source = if committing && target == Target::Source {
                        scene.remote.as_ref().context("PR source snapshot required")?
                    } else if committing {
                        &scene.head
                    } else {
                        &scene.work
                    };
                    source
                        .iter()
                        .find(|r| key(r) == k)
                        .and_then(translation)
                        .map(str::to_owned)
                } else {
                    if !cache.contains_key(sid) {
                        let path = format!("{SCENES}/{sid}.jsonl");
                        let bytes = if !committing {
                            std::fs::read(safe_path(&self.opt.root, &path)?)?
                        } else {
                            let rev = if target == Target::Source {
                                self.opt
                                    .pr
                                    .as_ref()
                                    .and_then(|pr| pr.info["headRefOid"].as_str())
                                    .context("missing PR HEAD")?
                            } else {
                                &self.head
                            };
                            git::bytes(&self.opt.root, &["show", &format!("{rev}:{path}")])?
                        };
                        cache.insert(sid, field(parse_rows(&bytes, &path)?, "translation"));
                    }
                    cache[sid].get(k).cloned()
                };
                texts.insert(text.with_context(|| format!("{} missing linked body {k}", link.doc))?);
            }
            ensure!(
                texts.len() == 1,
                "{} · {} must match exactly: {}",
                link.doc,
                link.title,
                link.keys.join("、")
            );
        }
        Ok(())
    }
    pub(crate) fn prepare_commit(
        &self,
        choices: &Choices,
        target: Target,
    ) -> Result<(Choices, BTreeMap<String, Vec<u8>>)> {
        let effective = self.effective(choices.clone(), true, target)?;
        let mut files = BTreeMap::new();
        for (sid, selected) in &effective {
            let scene = self.scene(sid)?;
            self.snapshot(scene)?;
            for (key, choice) in selected {
                if let Some(row) = scene.resolve(key, choice)? {
                    let text = translation(&row).unwrap_or("");
                    self.docs
                        .contract
                        .enforce(key, scene.jp.get(key).map_or("", String::as_str), text)?;
                    self.docs
                        .catalog
                        .enforce(key, scene.jp.get(key).map_or("", String::as_str), text)?;
                } else {
                    ensure!(
                        self.docs
                            .contract
                            .bindings
                            .expected(key, scene.jp.get(key).map_or("", String::as_str))
                            .is_none(),
                        "cannot delete name-tag binding {key}"
                    );
                }
            }
            let rows = Self::merged_target(scene, selected, target)?;
            let head = if target == Target::Source {
                scene.remote.as_ref().context("PR source snapshot required")?
            } else {
                &scene.head
            };
            if rows != *head {
                files.insert(scene.path.clone(), storage::serialize(&rows));
            }
        }
        if !files.is_empty() {
            self.store.verify_reviewed(&effective)?;
            self.check_groups(&effective, true, target)?;
        }
        Ok((effective, files))
    }
}
