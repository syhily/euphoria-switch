use std::collections::BTreeMap;

use anyhow::Context;
use anyhow::Result;
use anyhow::ensure;
use serde_json::Value;
use serde_json::json;

use crate::review::Rows;
use crate::review::key;
use crate::review::model::Base;
use crate::review::model::Choice;
use crate::review::model::Choices;
use crate::review::model::Scene;
use crate::review::model::translation;
use crate::review::proposals::Target;
use crate::review::workflow::Review;

impl Review {
    pub(crate) fn effective(&self, mut choices: Choices, commit: bool, target: Target) -> Result<Choices> {
        if self.opt.pr.is_none() {
            return Ok(choices);
        }
        ensure!(
            target != Target::Feedback,
            "feedback mode does not allow writing manuscripts"
        );
        for (sid, group) in &mut choices {
            let scene = self.scene(sid)?;
            for (k, c) in group.iter() {
                let row = scene.resolve(k, c)?.context("PR cannot delete entries")?;
                if target == Target::Source {
                    ensure!(
                        scene
                            .remote
                            .as_ref()
                            .is_some_and(|rows| rows.iter().any(|r| key(r) == k))
                            && !scene.offers.as_ref().and_then(|m| m.get(k)).is_some_and(|o| o.blocked),
                        "{k} differs in source structure or original text; cannot push"
                    );
                }
                if !commit && !matches!(c, Choice::Pick(Base::Old)) {
                    let jp = scene.jp.get(k).context("missing Japanese source")?;
                    let text = translation(&row).context("missing translation")?;
                    self.docs.contract.enforce(k, jp, text)?;
                    self.docs.catalog.enforce(k, jp, text)?;
                }
            }
            if commit {
                group.retain(|_, c| {
                    !matches!(
                        (target, c),
                        (Target::Local, Choice::Pick(Base::Old)) | (Target::Source, Choice::Pick(Base::New))
                    )
                });
            }
        }
        choices.retain(|_, g| !g.is_empty());
        Ok(choices)
    }
    pub(crate) fn merged_target(scene: &Scene, selected: &BTreeMap<String, Choice>, target: Target) -> Result<Rows> {
        if target == Target::Source {
            scene.merged_remote(selected)
        } else {
            scene.merged(selected, true)
        }
    }
    pub(crate) fn preview_target(&self, choices: &Choices, target: Target) -> Result<Value> {
        let mut result = json!({});
        let choices = self.effective(choices.clone(), true, target)?;
        for (id, selected) in &choices {
            let scene = self.scene(id)?;
            self.snapshot(scene)?;
            let rows = Self::merged_target(scene, selected, target)?;
            result[id] = Value::Array(
                rows.iter()
                    .map(|row| json!([key(row), row["translation"], row["line"]]))
                    .collect(),
            );
        }
        Ok(result)
    }
    pub(crate) fn preview(&mut self, choices: &Choices, target: Target) -> Result<Value> {
        self.sync_head()?;
        ensure!(
            self.opt.pr.is_some() || target == Target::Local,
            "unknown commit target"
        );
        if target == Target::Sync {
            let local = self.preview_target(choices, Target::Local)?;
            let source = self.preview_target(choices, Target::Source)?;
            let pr_head = self
                .opt
                .pr
                .as_ref()
                .and_then(|pr| pr.info["headRefOid"].as_str())
                .context("missing PR HEAD")?;
            return Ok(
                json ! ({ "head" : self . head , "prHead" : pr_head , "scenes" : local , "sourceScenes" : source , }),
            );
        }
        let result = self.preview_target(choices, target)?;
        let head = if target == Target::Source {
            self.opt
                .pr
                .as_ref()
                .and_then(|pr| pr.info["headRefOid"].as_str())
                .context("missing PR HEAD")?
        } else {
            &self.head
        };
        Ok(json ! ({ "head" : head , "scenes" : result }))
    }
}
