use super::*;
use std::collections::BTreeSet;
use std::path::Path;

#[derive(Default)]
pub(crate) struct Contract {
    rules: BTreeMap<String, Spec>,
    pub bindings: crate::bindings::Bindings,
}
pub(crate) struct Spec {
    pub title: String,
    pub action: String,
    pub block: bool,
    pub doc: String,
}
impl Contract {
    pub fn parse(&mut self, raw: &str) -> Result<()> {
        let known = quality::checks("", "")
            .into_iter()
            .map(|(id, _)| id)
            .chain(["speaker_prefix", "registration"])
            .collect::<BTreeSet<_>>();
        let mut active = false;
        let mut header = false;
        for (i, line) in raw.lines().map(str::trim).enumerate() {
            if let Some(name) = documents::schema::section(line) {
                active = name == "机械检查契约";
                continue;
            }
            if line == "<!-- yu:end -->" {
                active = false;
                continue;
            }
            if line.starts_with("## ") {
                active = line == "## 机械检查契约";
                continue;
            }
            if !active
                || !line.starts_with('|')
                || line.trim_matches(['|', '-', ':', ' ']).is_empty()
            {
                continue;
            }
            let doc = format!("checks.md:L{}", i + 1);
            ensure!(
                line.ends_with('|'),
                "{doc} mechanical check table missing terminator"
            );
            let cells: Vec<_> = line.trim_matches('|').split('|').map(str::trim).collect();
            if !header {
                ensure!(
                    cells == ["规则 ID", "判定", "等级", "处理"],
                    "bad {doc} mechanical check table header"
                );
                header = true;
                continue;
            }
            let [id, title, level, action] = cells.as_slice() else {
                bail!("{doc} contract must have four columns")
            };
            ensure!(known.contains(id), "{doc} missing rule implementation {id}");
            ensure!(
                !title.is_empty() && !action.is_empty() && matches!(*level, "阻断" | "复核"),
                "invalid {doc} contract"
            );
            let block = *level == "阻断";
            ensure!(
                block
                    || !matches!(
                        *id,
                        "gbk" | "empty" | "newline_tab" | "speaker_prefix" | "registration"
                    ),
                "{doc} data-integrity constraint must be blocking"
            );
            ensure!(
                self.rules
                    .insert(
                        id.to_string(),
                        Spec {
                            title: title.to_string(),
                            action: action.to_string(),
                            block,
                            doc
                        }
                    )
                    .is_none(),
                "duplicate rule ID {id}"
            );
        }
        for id in known {
            ensure!(
                self.rules.contains_key(id),
                "checks.md missing detector contract {id}"
            );
        }
        Ok(())
    }
    pub fn load_bindings(&mut self, input: &Path) -> Result<()> {
        self.bindings = crate::bindings::Bindings::load(input)?;
        Ok(())
    }
    pub fn specs(&self) -> impl Iterator<Item = (&String, &Spec)> {
        self.rules.iter()
    }
    pub fn check(&self, key: &str, text: &str, jp: &str) -> BTreeMap<&'static str, &Spec> {
        let mut hits = quality::issues(text, jp);
        if let Some(id) = self.bindings.violation(key, jp, text) {
            hits.insert(id);
        }
        hits.into_iter().map(|id| (id, &self.rules[id])).collect()
    }
    pub fn enforce(&self, key: &str, jp: &str, text: &str) -> Result<()> {
        for (id, spec) in self.check(key, text, jp) {
            ensure!(
                !spec.block,
                "blocking commit constraint: {key} · {id} · {} · {}",
                spec.title,
                spec.action
            );
        }
        Ok(())
    }
}
