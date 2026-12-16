use super::*;

#[derive(Default, PartialEq, Eq)]
pub(crate) struct Inventory(BTreeMap<String, Vec<String>>);

impl Index {
    pub(crate) fn inventory(&self) -> Inventory {
        let mut entries = BTreeMap::<String, Vec<String>>::new();
        let mut add = |id: String, body: String| entries.entry(id).or_default().push(body);
        for (path, raw) in &self.sources {
            if path.ends_with("/README.md") {
                continue;
            }
            let mut header = String::new();
            let mut section = "";
            for line in raw.lines() {
                if let Some(t) = line.strip_prefix("## ") {
                    section = t;
                }
                if let Some(t) = schema::section(line) {
                    section = t;
                }
                if !line.starts_with('|') {
                    header.clear();
                    continue;
                }
                let c: Vec<_> = line
                    .trim_matches('|')
                    .split('|')
                    .map(|v| v.trim().trim_matches('`'))
                    .collect();
                if header.is_empty() {
                    header = c.join("|");
                    continue;
                }
                if line.trim_matches(['|', '-', ':', ' ']).is_empty() {
                    continue;
                }
                let id = match header.as_str() {
                    "日文|译法|级别|说明" => format!("词条 {}", c[0]),
                    "译文用词|译法|级别|说明" => format!("禁用 {}", c[0]),
                    "范围|日文|译法|理由" => format!("语境 {} {}", c[0], c[1]),
                    "范围|译文用词|译法|说明" => format!("条件禁用 {} {}", c[0], c[1]),
                    "限定译名|日文词形|允许范围|说明" => format!("限定 {}", c[0]),
                    "禁用词|保留词" => format!("豁免 {}", c[0]),
                    "词组|日文词形" => format!("词组 {}", c[0]),
                    "规则 ID|判定|等级|处理" => format!("检测器 {}", c[0]),
                    "场景|类型|审校要点" => format!("声线 {section} {} {}", c[0], c[1]),
                    "说话人|日文称呼|对象|对读译法" => {
                        format!("称呼 {} {}", c[0], c[1])
                    }
                    "核对方式|事件|对应 key|取舍依据" => format!("关联 {}", c[1]),
                    "类别|类型|模式|提示" => format!("扫描规则 {} {} {}", c[0], c[1], c[2]),
                    "场景|类型|事件|审校要点" => format!("场景要点 {} {}", c[0], c[1]),
                    "场景|H 行|主要说话人|样例 key" => format!("场景 {}", c[0]),
                    "绑定 ID|核对要求" | "审次 ID|标题|审校要点" => continue,
                    "在 Review 里|看什么" | "分段|场号|定位" => continue,
                    _ => format!("{} {}", header.split('|').next().unwrap(), c[0]),
                };
                add(id, c.join(" | "));
            }
        }
        for q in &self.quotations {
            add(format!("正例 {}", q.keys.join("、")), q.text.clone());
        }
        for (id, text) in &self.signals.negative {
            add(format!("反例 {}", self.docs[id]["title"]), text.clone());
        }
        for values in entries.values_mut() {
            values.sort();
        }
        Inventory(entries)
    }
}

impl Inventory {
    pub(crate) fn compare(&self, prior: &Self) -> Vec<String> {
        let mut risky = vec![];
        let mut counts = [0; 3];
        for key in self.0.keys().chain(prior.0.keys()).collect::<BTreeSet<_>>() {
            let old = prior.0.get(key).map(Vec::as_slice).unwrap_or_default();
            let new = self.0.get(key).map(Vec::as_slice).unwrap_or_default();
            if old == new {
                continue;
            }
            let op = if old.is_empty() {
                0
            } else if new.is_empty() {
                2
            } else {
                1
            };
            counts[op] += 1;
            let level = |v: &String| match v.split(" | ").nth(2) {
                Some("固定" | "阻断") => 2,
                Some("复核") => 1,
                _ => 0,
            };
            let weakened = old.len() > new.len()
                || match key.split_whitespace().next().unwrap() {
                    "检测器" | "词条" => {
                        old.iter().map(level).max() > new.iter().map(level).max()
                    }
                    "语境" | "豁免" | "限定" => old
                        .iter()
                        .map(|s| s.split(" | ").take(3).collect::<Vec<_>>())
                        .ne(new
                            .iter()
                            .map(|s| s.split(" | ").take(3).collect::<Vec<_>>())),
                    "关联" => {
                        old.iter().any(|s| s.starts_with("逐字 |"))
                            && new.iter().all(|s| !s.starts_with("逐字 |"))
                    }
                    _ => false,
                };
            let label = ["新增", "修改", "删除"][op];
            let line = format!("{label} {key}：{} → {}", old.join("；"), new.join("；"));
            if weakened {
                risky.push(line);
            } else {
                println!("{line}");
            }
        }
        println!(
            "Contract differences: added {}, modified {}, removed {}, needs confirmation {}",
            counts[0],
            counts[1],
            counts[2],
            risky.len()
        );
        risky
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compare_tracks_deletion_downgrade_and_new_exemption() {
        let inventory = |rows: &str| {
            let mut index = Index::default();
            index.sources.insert(
                "docs/translate/contracts/glossary.md".into(),
                format!("| 日文 | 译法 | 级别 | 说明 |\n| --- | --- | --- | --- |\n{rows}"),
            );
            index.inventory()
        };
        let a = "| クリア | 通关 | 固定 | — |";
        let b = "| 後輩 | 后辈 | 复核 | — |";
        let original = inventory(&format!("{a}\n{b}"));
        assert!(inventory(&format!("{b}\n{a}"))
            .compare(&original)
            .is_empty());
        assert_eq!(inventory(b).compare(&original).len(), 1);
        assert_eq!(
            inventory(&format!("{a}\n{b}").replace("固定", "参考"))
                .compare(&original)
                .len(),
            1
        );
        assert_eq!(
            inventory(&format!(
                "{a}\n{b}\n\n| 范围 | 日文 | 译法 | 理由 |\n| s1:pc2 | 後輩 | - | 省略 |"
            ))
            .compare(&original)
            .len(),
            1
        );
    }
}
