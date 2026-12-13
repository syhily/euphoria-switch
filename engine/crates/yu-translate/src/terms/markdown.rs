use super::*;
use Level::*;
fn range(s: &str) -> Result<(u32, u32)> {
    let (a, b) = s.split_once(['-', '–']).unwrap_or((s, s));
    let (a, b) = (
        a.parse()?,
        b.trim_start_matches("pc").trim_start_matches('s').parse()?,
    );
    ensure!(a <= b, "范围逆序 {s}");
    Ok((a, b))
}
impl Scope {
    fn parse(s: &str) -> Result<Self> {
        Ok(match s {
            "全部" => Self::All,
            "H" => Self::Adult(true),
            "普通" => Self::Adult(false),
            _ if s.starts_with('s') => {
                if let Some((sid, pc)) = s[1..].split_once(":pc") {
                    let (a, b) = range(pc)?;
                    Self::Pc(sid.parse()?, a, b)
                } else {
                    let (a, b) = range(&s[1..])?;
                    Self::Scene(a, b)
                }
            }
            _ => {
                let (kind, v) = s.split_once('：').context("缺少范围类型")?;
                ensure!(!v.is_empty(), "范围为空");
                match kind {
                    "路线" => Self::Route(v.into()),
                    "阶段" => Self::Stage(v.into()),
                    "角色" => Self::Speaker(v.into()),
                    "原文" => Self::Source(v.into()),
                    _ => bail!("未知范围 {s}"),
                }
            }
        })
    }
    fn overlaps(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Pc(s, a, b), Self::Pc(t, c, d)) => s == t && a <= d && b >= c,
            (Self::Scene(a, b), Self::Scene(c, d)) => a <= d && b >= c,
            _ => self == other,
        }
    }
}
fn level(s: &str) -> Result<Level> {
    match s {
        "禁用" => Ok(Hard),
        "固定" => Ok(Required),
        "复核" => Ok(Review),
        "参考" => Ok(Reference),
        _ => bail!("未知等级 {s}"),
    }
}
fn matcher(map: &BTreeMap<String, Vec<Rule>>) -> Result<Option<Regex>> {
    let mut words: Vec<_> = map.keys().collect();
    if words.is_empty() {
        return Ok(None);
    }
    words.sort_by_key(|s| std::cmp::Reverse(s.len()));
    Ok(Some(Regex::new(
        &words
            .into_iter()
            .map(|s| regex::escape(s))
            .collect::<Vec<_>>()
            .join("|"),
    )?))
}
impl Catalog {
    pub fn parse(&mut self, file: &str, raw: &str) -> Result<()> {
        let mut header = String::new();
        let mut section = "";
        for (i, raw_line) in raw.lines().enumerate() {
            let line = raw_line.trim();
            if let Some(s) = line.strip_prefix("## ") {
                section = s;
            }
            if !line.starts_with('|') {
                header.clear();
                continue;
            }
            let doc = format!("{file}:L{}", i + 1);
            ensure!(line.len() > 1 && line.ends_with('|'), "{doc} 缺少结尾竖线");
            let cells = line[1..line.len() - 1]
                .split('|')
                .map(|s| s.trim().trim_matches('`'))
                .collect::<Vec<_>>();
            if line.trim_matches(['|', '-', ':', ' ']).is_empty() {
                continue;
            }
            if header.is_empty()
                && matches!(
                    cells.first(),
                    Some(
                        &("日文"
                            | "译文用词"
                            | "范围"
                            | "禁用词"
                            | "词组"
                            | "限定译名"
                            | "原文"
                            | "书面／学术词")
                    )
                )
            {
                header = cells.join("|");
                continue;
            }
            self.row(file, section, &header, &cells, &doc)
                .with_context(|| doc)?;
        }
        Ok(())
    }
    fn row(
        &mut self,
        file: &str,
        section: &str,
        header: &str,
        c: &[&str],
        doc: &str,
    ) -> Result<()> {
        ensure!(
            c.iter().all(|v| !v.is_empty() && !v.contains('\u{200b}')),
            "空单元格或零宽字符"
        );
        let (source, expected, level, scope, reason) = match (header, c) {
            ("日文|译法|级别|说明", [s, t, l, n]) => {
                let l = level(l)?;
                ensure!(l != Hard, "禁词须放入译文用词表");
                (*s, *t, l, Scope::All, *n)
            }
            ("译文用词|译法|级别|说明", [s, t, "禁用", n]) => {
                (*s, *t, Hard, Scope::All, *n)
            }
            ("范围|译文用词|译法|说明", [sc, s, t, n]) => {
                (*s, *t, Hard, Scope::parse(sc)?, *n)
            }
            ("范围|日文|译法|理由", [sc, s, t, n]) => {
                ensure!(*sc != "全部" && *n != "—", "例外需有范围及理由");
                (
                    *s,
                    *t,
                    if *t == "-" || t.starts_with('→') {
                        Reference
                    } else {
                        Required
                    },
                    Scope::parse(sc)?,
                    *n,
                )
            }
            ("限定译名|日文词形|允许范围|说明", [name, words, scopes, note]) => {
                let scopes = scopes
                    .split('、')
                    .map(Scope::parse)
                    .collect::<Result<Vec<_>>>()?;
                let words = words.split('、').map(str::to_owned).collect();
                self.restricted.push((
                    Rule {
                        source: name.to_string(),
                        expected: "请核对原文名签和允许范围".into(),
                        level: Hard,
                        doc: doc.into(),
                        scope: Scope::All,
                        reason: note.to_string(),
                    },
                    words,
                    scopes,
                ));
                return Ok(());
            }
            ("禁用词|保留词", [s, allowed]) => {
                for a in allowed.split('／') {
                    ensure!(a != *s && a.contains(s), "保留词未包含禁词 {s}");
                    self.exceptions
                        .entry(s.to_string())
                        .or_default()
                        .push(a.into());
                }
                return Ok(());
            }
            ("词组|日文词形", [group, words]) => {
                for w in words.split('、') {
                    ensure!(
                        self.groups.insert(w.into(), group.to_string()).is_none(),
                        "重复关联 {w}"
                    );
                }
                return Ok(());
            }
            ("", [s, t, ..]) if file == "glossary.md" && c.len() <= 3 => {
                let sources: Vec<_> = s.split('／').collect();
                let targets: Vec<_> = t.split('。').next().unwrap().split('／').collect();
                for (i, source) in sources.iter().enumerate() {
                    let target = if sources.len() == targets.len() {
                        targets[i]
                    } else {
                        t
                    };
                    let src = source.split('（').next().unwrap();
                    let mode = if section.starts_with("H ") && c.get(2) == Some(&"译文") {
                        "禁用"
                    } else {
                        "参考"
                    };
                    self.row(
                        file,
                        section,
                        if mode == "禁用" {
                            "译文用词|译法|级别|说明"
                        } else {
                            "日文|译法|级别|说明"
                        },
                        &[src, target, mode, "—"],
                        doc,
                    )?;
                }
                return Ok(());
            }
            _ => bail!("无法解析规则表 {header}：{}", c.join(" | ")),
        };
        ensure!(expected.split('／').all(|v| !v.trim().is_empty()), "空译法");
        let map = if level == Hard {
            &mut self.bans
        } else if scope != Scope::All {
            &mut self.overrides
        } else {
            &mut self.rules
        };
        let rules = map.entry(source.to_owned()).or_default();
        for prior in rules.iter() {
            ensure!(
                !scope.overlaps(&prior.scope)
                    || level == Reference
                        && prior.level == Reference
                        && expected != prior.expected
                        && scope == Scope::All,
                "与 {} 重复或冲突：{source}",
                prior.doc
            );
        }
        rules.push(Rule {
            source: source.into(),
            expected: expected.into(),
            level,
            doc: doc.into(),
            scope,
            reason: reason.into(),
        });
        Ok(())
    }
    pub fn compile(&mut self, scenes: BTreeMap<u32, (String, String, bool)>) -> Result<()> {
        self.scenes = scenes;
        self.landings.clear();
        for r in self.overrides.values().flatten() {
            if let Some(raw) = r.expected.strip_prefix('→') {
                let Scope::Pc(s, a, b) = r.scope else {
                    bail!("{} 跨条译出需指定一个 pc", r.doc)
                };
                let (to, target) = raw
                    .split_once(':')
                    .context("跨条译法格式应为 →pc编号:译法")?;
                let pc = to.strip_prefix("pc").context("缺少 pc")?.parse::<u32>()?;
                ensure!(
                    a == b && a != pc && !target.trim().is_empty() && target != "-",
                    "{} 无效跨条落点",
                    r.doc
                );
                self.landings
                    .entry(format!("word:s{s}:pc{pc}"))
                    .or_default()
                    .push((
                        format!("word:s{s}:pc{a}"),
                        Rule {
                            source: r.source.clone(),
                            expected: target.into(),
                            scope: Scope::Pc(s, pc, pc),
                            level: Required,
                            doc: r.doc.clone(),
                            reason: r.reason.clone(),
                        },
                    ));
            }
        }
        for (k, rs) in &self.overrides {
            ensure!(
                self.rules.contains_key(k),
                "{} 未定义日文词条 {k}",
                rs[0].doc
            );
        }
        for k in self.exceptions.keys() {
            ensure!(self.bans.contains_key(k), "豁免的禁用词未登记 {k}");
        }
        for (r, words, scopes) in &self.restricted {
            ensure!(
                words.iter().all(|w| self.rules.contains_key(w))
                    && scopes
                        .iter()
                        .all(|s| matches!(s, Scope::Pc(..) | Scope::Scene(..))),
                "{} 无效限定译名范围或词形",
                r.doc
            );
        }
        for k in self.groups.keys() {
            ensure!(self.rules.contains_key(k), "关联词形未登记 {k}");
        }
        for r in self
            .rules
            .values()
            .chain(self.overrides.values())
            .flatten()
            .filter(|r| r.level == Required)
        {
            ensure!(
                !r.expected.split('／').all(|t| self
                    .bans
                    .get(t)
                    .is_some_and(|rs| rs.iter().any(|r| r.scope == Scope::All))),
                "{} 固定译法与禁用词冲突",
                r.doc
            );
        }
        self.jp = matcher(&self.rules)?;
        self.cn = matcher(&self.bans)?;
        Ok(())
    }
}
