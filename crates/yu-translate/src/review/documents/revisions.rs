use super::*;
use crate::review::model::translation;

impl Index {
    pub fn baseline(&self) -> Value {
        json!({"sources":self.sources,"bindings":self.contract.bindings})
    }
    pub(in crate::review) fn previous(
        snapshot: &Value,
        aux: bool,
        checks_fallback: Option<&str>,
    ) -> Result<Self> {
        let mut index = Self::from_sources(
            serde_json::from_value(snapshot["sources"].clone())?,
            checks_fallback,
        )?;
        index.contract.bindings = serde_json::from_value(snapshot["bindings"].clone())?;
        if aux {
            index.link_choices();
        }
        Ok(index)
    }
    pub(in crate::review) fn files_changed(&self, root: &Path) -> Result<bool> {
        for name in files() {
            let path = source_path(name);
            let source = storage::optional(&root.join(&path))?
                .map(String::from_utf8)
                .transpose()?
                .map(|s| s.replace("\r\n", "\n"));
            if self.sources.get(&path) != source.as_ref() {
                return Ok(true);
            }
        }
        Ok(self.contract.bindings
            != crate::bindings::Bindings::load(&root.join("switch/assets/translate"))?)
    }
    pub fn verify_files(&self, root: &Path) -> Result<()> {
        ensure!(
            !self.files_changed(root)?,
            "契约、角色表或绑定已更新，请重新生成审校页"
        );
        Ok(())
    }
    fn citation(&self, id: &str) -> String {
        let d = &self.docs[id];
        ["title", "role", "excerpt", "arc"]
            .iter()
            .filter_map(|k| d[*k].as_str())
            .collect::<Vec<_>>()
            .join(" · ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }
    fn context(&self, scene: &Scene) -> BTreeSet<String> {
        let sid = &scene.id;
        let mut data = BTreeSet::new();
        if let Some(n) = sid.strip_prefix('s').and_then(|s| s.parse().ok()) {
            data.insert(format!("路线：{}", self.route(n)));
            for doc in self.guides(n) {
                data.insert(self.citation(doc));
            }
        }
        for doc in self.references(sid) {
            data.insert(self.citation(doc));
        }
        data
    }
    fn evidence(
        &self,
        scene: &Scene,
        k: &str,
        text: &str,
        address: Option<&Vec<Value>>,
        speakers: &[&str],
    ) -> (BTreeSet<String>, u8) {
        let jp = scene.jp.get(k).map_or("", String::as_str);
        let mut rules = BTreeSet::new();
        let mut rank = 0;
        for (id, spec) in self.contract.check(k, text, jp) {
            rules.insert(format!(
                "{id} · {} · {} · {}",
                if spec.block { "阻断" } else { "复核" },
                spec.title,
                spec.action
            ));
            rank = rank.max(if spec.block { 2 } else { 1 });
        }
        if let Some(prefix) = self.contract.bindings.expected(k, jp) {
            rules.insert(format!("名签：{prefix}"));
        }
        for f in self.catalog.evaluate(k, jp, text) {
            rules.insert(format!(
                "{} · {} · {}",
                f.message(),
                f.reason,
                self.citation(f.doc)
            ));
            if f.violation {
                rank = rank.max(if f.level.blocking() { 2 } else { 1 });
            }
        }
        for d in self.references(k).iter().chain(self.recommended(jp)) {
            rules.insert(self.citation(d));
            if self.docs[d]["kind"] == "link" {
                if let Some(link) = self.links.iter().find(|l| &l.doc == d) {
                    rules.insert(link.keys.join("、"));
                }
            }
        }
        for doc in address
            .into_iter()
            .flatten()
            .filter_map(|a| a["doc"].as_str())
        {
            rules.insert(self.citation(doc));
        }
        for name in speakers {
            for doc in self.voices.for_speaker(&scene.id, name) {
                rules.insert(self.citation(doc));
            }
        }
        (rules, rank)
    }
    pub(in crate::review) fn changes(
        &self,
        old: &Index,
        scene: &Scene,
        state: &Value,
    ) -> BTreeMap<String, Value> {
        let mut result = BTreeMap::new();
        let prior = old.context(scene);
        let current = self.context(scene);
        let a = old.addresses(&scene.work, &scene.jp);
        let b = self.addresses(&scene.work, &scene.jp);
        let mut line = None;
        let mut speakers = vec![];
        let mut earlier = vec![];
        for r in &scene.work {
            let k = key(r);
            let jp = scene.jp.get(k).map_or("", String::as_str);
            if line.is_none() || line != r["line"].as_u64() {
                speakers = self.speaker_names(jp);
                earlier = old.speaker_names(jp);
            }
            line = r["line"].as_u64();
            let choice = &state["choices"][&scene.id][k];
            let work = translation(r).unwrap_or("");
            let text = if choice == "old" {
                scene
                    .pair(k)
                    .ok()
                    .and_then(|p| p.0)
                    .and_then(translation)
                    .unwrap_or("")
            } else {
                choice["text"].as_str().unwrap_or(work)
            };
            let (mut before, _) = old.evidence(scene, k, text, a.get(k), &earlier);
            let (mut after, rank) = self.evidence(scene, k, text, b.get(k), &speakers);
            for base in ["old", "new"] {
                if let Some(draft) = state["drafts"][format!("{k}:{base}")].as_str() {
                    for (index, set) in [(old, &mut before), (self, &mut after)] {
                        for f in index
                            .catalog
                            .evaluate(k, jp, draft)
                            .into_iter()
                            .filter(|f| f.violation)
                        {
                            set.insert(format!("草稿：{} · {}", f.message(), f.reason));
                        }
                        for (id, spec) in index.contract.check(k, draft, jp) {
                            set.insert(format!("草稿：{id} · {} · {}", spec.block, spec.action));
                        }
                    }
                }
            }
            if prior != current {
                before.extend(prior.iter().cloned());
                after.extend(current.iter().cloned());
            }
            if before == after {
                continue;
            }
            let removed = before.difference(&after).collect::<Vec<_>>();
            let added = after.difference(&before).collect::<Vec<_>>();
            let status = if rank == 2 {
                "明确违反"
            } else if rank == 1
                || added.is_empty()
                || added.iter().any(|s| !s.starts_with("固定："))
            {
                "需重审"
            } else {
                "现稿符合"
            };
            result.insert(
                k.to_owned(),
                json!({"scene":scene.id,"before":removed,"after":added,"status":status}),
            );
        }
        result
    }
}
