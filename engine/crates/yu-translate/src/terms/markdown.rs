use super::*;
use Level::*;
fn range(s: &str) -> Result<(u32, u32)> {
    let (a, b) = s.split_once(['-', '–']).unwrap_or((s, s));
    let (a, b) = (
        a.parse()?,
        b.trim_start_matches("pc").trim_start_matches('s').parse()?,
    );
    ensure!(a <= b, "reversed range {s}");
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
                let (kind, v) = s.split_once('：').context("missing scope type")?;
                ensure!(!v.is_empty(), "scope is empty");
                match kind {
                    "路线" => Self::Route(v.into()),
                    "阶段" => Self::Stage(v.into()),
                    "角色" => Self::Speaker(v.into()),
                    "原文" => Self::Source(v.into()),
                    _ => bail!("unknown scope {s}"),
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
        _ => bail!("unknown level {s}"),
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
            ensure!(
                line.len() > 1 && line.ends_with('|'),
                "{doc} missing trailing pipe"
            );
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
            "empty cell or zero-width character"
        );
        let (source, expected, level, scope, reason) = match (header, c) {
            ("日文|译法|级别|说明", [s, t, l, n]) => {
                let l = level(l)?;
                ensure!(
                    l != Hard,
                    "banned words must be placed in the translation-wording table"
                );
                (*s, *t, l, Scope::All, *n)
            }
            ("译文用词|译法|级别|说明", [s, t, "禁用", n]) => {
                (*s, *t, Hard, Scope::All, *n)
            }
            ("范围|译文用词|译法|说明", [sc, s, t, n]) => {
                (*s, *t, Hard, Scope::parse(sc)?, *n)
            }
            ("范围|日文|译法|理由", [sc, s, t, n]) => {
                ensure!(
                    *sc != "全部" && *n != "—",
                    "exceptions need a scope and reason"
                );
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
                    Rule::new(
                        name,
                        "check the source name tag and allowed range",
                        Hard,
                        doc,
                        Scope::All,
                        note,
                    ),
                    words,
                    scopes,
                ));
                return Ok(());
            }
            ("禁用词|保留词", [s, allowed]) => {
                for a in allowed.split('／') {
                    ensure!(
                        a != *s && a.contains(s),
                        "retained word does not contain banned word {s}"
                    );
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
                        "duplicate association {w}"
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
            _ => bail!("cannot parse rule table {header}: {}", c.join(" | ")),
        };
        ensure!(
            expected.split('／').all(|v| !v.trim().is_empty()),
            "empty translation"
        );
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
                "duplicate or conflict with {}: {source}",
                prior.doc
            );
        }
        rules.push(Rule::new(source, expected, level, doc, scope, reason));
        Ok(())
    }
    pub fn compile(&mut self, scenes: BTreeMap<u32, (String, String, bool)>) -> Result<()> {
        self.scenes = scenes;
        self.landings.clear();
        for r in self.overrides.values().flatten() {
            if let Some(raw) = r.expected.strip_prefix('→') {
                let Scope::Pc(s, a, b) = r.scope else {
                    bail!("{} cross-entry translation must specify one pc", r.doc)
                };
                let (to, target) = raw
                    .split_once(':')
                    .context("cross-entry translation format must be →pcNUMBER:translation")?;
                let pc = to
                    .strip_prefix("pc")
                    .context("missing pc")?
                    .parse::<u32>()?;
                ensure!(
                    a == b && a != pc && !target.trim().is_empty() && target != "-",
                    "{} invalid cross-entry target",
                    r.doc
                );
                self.landings
                    .entry(format!("word:s{s}:pc{pc}"))
                    .or_default()
                    .push((
                        format!("word:s{s}:pc{a}"),
                        Rule::new(
                            &r.source,
                            target,
                            Required,
                            &r.doc,
                            Scope::Pc(s, pc, pc),
                            &r.reason,
                        ),
                    ));
            }
        }
        for (k, rs) in &self.overrides {
            ensure!(
                self.rules.contains_key(k),
                "{} undefined Japanese entry {k}",
                rs[0].doc
            );
        }
        for k in self.exceptions.keys() {
            ensure!(
                self.bans.contains_key(k),
                "exempted banned word is not registered: {k}"
            );
        }
        for (r, words, scopes) in &self.restricted {
            ensure!(
                words.iter().all(|w| self.rules.contains_key(w))
                    && scopes
                        .iter()
                        .all(|s| matches!(s, Scope::Pc(..) | Scope::Scene(..))),
                "{} invalid restricted-name scope or form",
                r.doc
            );
        }
        for k in self.groups.keys() {
            ensure!(
                self.rules.contains_key(k),
                "associated word form is not registered: {k}"
            );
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
                "{} fixed translation conflicts with banned word",
                r.doc
            );
        }
        self.jp = matcher(&self.rules)?;
        self.cn = matcher(&self.bans)?;
        Ok(())
    }
}
