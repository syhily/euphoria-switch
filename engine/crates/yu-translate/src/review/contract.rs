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
            ensure!(line.ends_with('|'), "{doc} 机械检查表缺少结束符");
            let cells: Vec<_> = line.trim_matches('|').split('|').map(str::trim).collect();
            if !header {
                ensure!(
                    cells == ["规则 ID", "判定", "等级", "处理"],
                    "{doc} 机械检查表头错误"
                );
                header = true;
                continue;
            }
            let [id, title, level, action] = cells.as_slice() else {
                bail!("{doc} 契约应有四列")
            };
            ensure!(known.contains(id), "{doc} 缺少规则实现 {id}");
            ensure!(
                !title.is_empty() && !action.is_empty() && matches!(*level, "阻断" | "复核"),
                "{doc} 无效契约"
            );
            let block = *level == "阻断";
            ensure!(
                block
                    || !matches!(
                        *id,
                        "gbk" | "empty" | "newline_tab" | "speaker_prefix" | "registration"
                    ),
                "{doc} 数据完整性约束必须阻断"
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
                "重复规则 ID {id}"
            );
        }
        for id in known {
            ensure!(self.rules.contains_key(id), "checks.md 缺少检测器契约 {id}");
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
                "提交阻断约束：{key} · {id} · {} · {}",
                spec.title,
                spec.action
            );
        }
        Ok(())
    }
}
