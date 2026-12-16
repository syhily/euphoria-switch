use anyhow::{bail, ensure, Context, Result};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

mod markdown;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Level {
    Hard,
    Required,
    Review,
    Reference,
}
impl Level {
    pub fn name(self) -> &'static str {
        match self {
            Self::Hard => "hard",
            Self::Required => "required",
            Self::Review => "review",
            Self::Reference => "reference",
        }
    }
    pub fn blocking(self) -> bool {
        matches!(self, Self::Hard | Self::Required)
    }
}
#[derive(Debug)]
pub(crate) struct Rule {
    source: String,
    expected: String,
    level: Level,
    doc: String,
    scope: Scope,
    reason: String,
    identity: String,
}
#[derive(Debug, Default, PartialEq, Eq, serde::Serialize)]
enum Scope {
    #[default]
    All,
    Pc(u32, u32, u32),
    Scene(u32, u32),
    Speaker(String),
    Route(String),
    Stage(String),
    Adult(bool),
    Source(String),
}
#[derive(Default)]
pub(crate) struct Catalog {
    rules: BTreeMap<String, Vec<Rule>>,
    bans: BTreeMap<String, Vec<Rule>>,
    exceptions: BTreeMap<String, Vec<String>>,
    pub(crate) landings: BTreeMap<String, Vec<(String, Rule)>>,
    overrides: BTreeMap<String, Vec<Rule>>,
    groups: BTreeMap<String, String>,
    restricted: Vec<(Rule, Vec<String>, Vec<Scope>)>,
    jp: Option<Regex>,
    cn: Option<Regex>,
    scenes: BTreeMap<u32, (String, String, bool)>,
}
#[derive(Clone, Debug)]
pub(crate) struct Finding<'a> {
    pub level: Level,
    pub source: &'a str,
    pub expected: &'a str,
    pub doc: &'a str,
    pub reason: &'a str,
    pub violation: bool,
    pub verdict: &'static str,
    identity: &'a str,
}
impl<'a> Finding<'a> {
    pub fn id(&self) -> &'a str {
        self.identity
    }
    pub fn message(&self) -> String {
        let kind = match self.level {
            Level::Hard => "禁用",
            Level::Required => "固定",
            Level::Review => "复核",
            Level::Reference => "参考",
        };
        if self.expected.starts_with('→') {
            format!("跨条译出：{} {}", self.source, self.expected)
        } else if self.expected == "-" {
            format!("{}：{}", self.verdict, self.source)
        } else {
            format!("{kind}：{} → {}", self.source, self.expected)
        }
    }
}
impl Rule {
    fn finding(&self, verdict: &'static str) -> Finding<'_> {
        Finding {
            level: self.level,
            source: &self.source,
            expected: &self.expected,
            doc: &self.doc,
            reason: &self.reason,
            violation: matches!(verdict, "禁用" | "违反" | "待复核"),
            verdict,
            identity: &self.identity,
        }
    }
    fn new(
        source: &str,
        expected: &str,
        level: Level,
        doc: &str,
        scope: Scope,
        reason: &str,
    ) -> Self {
        let identity = format!(
            "term-{}",
            &crate::review::hash(
                &serde_json::to_vec(&(
                    doc.split(':').next(),
                    &scope,
                    source,
                    level == Level::Hard,
                    (level == Level::Reference && scope == Scope::All).then_some(expected)
                ))
                .unwrap()
            )[..24]
        );
        Self {
            source: source.to_owned(),
            expected: expected.to_owned(),
            level,
            doc: doc.to_owned(),
            scope,
            reason: reason.to_owned(),
            identity,
        }
    }
}
impl Scope {
    fn priority(&self) -> u8 {
        match self {
            Self::Pc(..) => 0,
            Self::Scene(..) => 1,
            Self::Source(_) => 2,
            Self::Speaker(_) => 3,
            _ => 4,
        }
    }
}
impl Catalog {
    fn applies(&self, scope: &Scope, key: &str, jp: &str) -> bool {
        let mut parts = key.split(':');
        let kind = parts.next();
        let sid = parts
            .next()
            .and_then(|s| s.strip_prefix('s')?.parse::<u32>().ok());
        let pc = parts
            .next()
            .and_then(|s| s.strip_prefix("pc")?.parse::<u32>().ok());
        let scene = sid.and_then(|s| self.scenes.get(&s));
        match scope {
            Scope::All => true,
            Scope::Scene(a, b) => sid.is_some_and(|s| (*a..=*b).contains(&s)),
            Scope::Pc(s, a, b) => {
                kind == Some("word")
                    && sid == Some(*s)
                    && pc.is_some_and(|p| (*a..=*b).contains(&p))
            }
            Scope::Speaker(who) => jp
                .split_once(['「', '『', '（'])
                .is_some_and(|(name, _)| name.rsplit('／').next() == Some(who)),
            Scope::Route(route) => scene.is_some_and(|s| &s.0 == route),
            Scope::Stage(stage) => scene.is_some_and(|s| &s.1 == stage),
            Scope::Adult(h) => scene.is_some_and(|s| s.2 == *h),
            Scope::Source(term) => jp.contains(term),
        }
    }
    pub fn scoped(&self, word: &str, k: &str, j: &str) -> bool {
        self.resolve(word, k, j).is_some()
    }
    pub fn known(&self, word: &str) -> bool {
        self.rules.contains_key(word)
    }
    pub fn matches<'a>(&'a self, jp: &'a str) -> impl Iterator<Item = &'a str> {
        self.jp
            .iter()
            .flat_map(move |re| re.find_iter(jp).map(|m| m.as_str()))
    }
    fn resolve<'a>(&'a self, word: &str, key: &str, jp: &str) -> Option<&'a Rule> {
        self.overrides
            .get(word)?
            .iter()
            .filter(|r| self.applies(&r.scope, key, jp))
            .min_by_key(|r| r.scope.priority())
    }
    pub fn evaluate(&self, key: &str, jp: &str, cn: &str) -> Vec<Finding<'_>> {
        let mut out = vec![];
        if let Some(re) = &self.cn {
            for m in re.find_iter(cn) {
                let word = m.as_str();
                if self.exceptions.get(word).is_some_and(|xs| {
                    xs.iter().any(|x| {
                        x.match_indices(word).any(|(offset, _)| {
                            m.start()
                                .checked_sub(offset)
                                .and_then(|i| cn.get(i..))
                                .is_some_and(|s| s.starts_with(x))
                        })
                    })
                }) {
                    continue;
                }
                for rule in &self.bans[word] {
                    if self.applies(&rule.scope, key, jp)
                        && !out.iter().any(|f: &Finding| f.doc == rule.doc)
                    {
                        out.push(rule.finding("禁用"));
                    }
                }
            }
        }
        for (_, rule) in self.landings.get(key).into_iter().flatten() {
            out.push(
                rule.finding(if rule.expected.split('／').any(|t| cn.contains(t)) {
                    "符合"
                } else {
                    "违反"
                }),
            );
        }
        let Some(re) = &self.jp else { return out };
        let mut seen = BTreeSet::new();
        for m in re.find_iter(jp) {
            let word = m.as_str();
            if !seen.insert(word) {
                continue;
            }
            let scoped = self.resolve(word, key, jp);
            let rules = scoped
                .map(std::slice::from_ref)
                .unwrap_or_else(|| self.rules[word].as_slice());
            for rule in rules {
                let verdict = if rule.expected.starts_with('→') {
                    "跨条译出"
                } else if rule.expected == "-" {
                    "语境豁免"
                } else if rule.level == Level::Reference {
                    "参考"
                } else if let Some(i) = rule.expected.split('／').position(|t| cn.contains(t)) {
                    if i > 0 {
                        "允许变体"
                    } else if scoped.is_some() {
                        "语境符合"
                    } else {
                        "符合"
                    }
                } else if rule.level == Level::Review {
                    "待复核"
                } else {
                    "违反"
                };
                out.push(rule.finding(verdict));
            }
        }
        if key.starts_with("word:") {
            for (rule, words, scopes) in &self.restricted {
                if cn.contains(&rule.source)
                    && !(words.iter().any(|w| seen.contains(w.as_str()))
                        && scopes.iter().any(|s| self.applies(s, key, jp)))
                {
                    out.push(rule.finding("禁用"));
                }
            }
        }
        out
    }
    pub fn enforce(&self, key: &str, jp: &str, cn: &str) -> Result<()> {
        for f in self.evaluate(key, jp, cn) {
            ensure!(
                !f.violation || !f.level.blocking(),
                "{key} · {} · {}",
                f.message(),
                f.doc
            );
        }
        Ok(())
    }
    pub fn terms(&self) -> Vec<Value> {
        self.rules.values().flatten().map(|r|json!({"source":r.source,"expected":r.expected,"doc":r.doc,"level":r.level.name(),"group":self.group(&r.source)})).collect()
    }
    fn group<'a>(&'a self, word: &'a str) -> &'a str {
        self.groups.get(word).map_or(word, String::as_str)
    }
    pub fn query_groups<'a>(&'a self, jp: &str) -> BTreeSet<&'a str> {
        let mut groups = self.groups(jp);
        for group in self.groups.values().filter(|g| g.as_str() == jp) {
            groups.insert(group);
        }
        groups
    }
    pub fn groups<'a>(&'a self, jp: &str) -> BTreeSet<&'a str> {
        self.jp
            .iter()
            .flat_map(|re| re.find_iter(jp))
            .map(|m| self.group(&self.rules[m.as_str()][0].source))
            .collect()
    }
    pub fn audit(&self, rows: &BTreeMap<String, String>) -> Result<()> {
        let mut used = BTreeSet::new();
        let mut hits = 0;
        for (key, jp) in rows {
            if let Some(re) = &self.jp {
                for m in re.find_iter(jp) {
                    hits += 1;
                    if let Some(rule) = self.resolve(m.as_str(), key, jp) {
                        for other in &self.overrides[m.as_str()] {
                            ensure!(
                                other.doc == rule.doc
                                    || !self.applies(&other.scope, key, jp)
                                    || other.scope.priority() != rule.scope.priority(),
                                "{key} same-priority context conflict: {}、{}",
                                rule.doc,
                                other.doc
                            );
                        }
                        used.insert(&rule.doc);
                    }
                }
            }
        }
        for (r, words, scopes) in &self.restricted {
            for scope in scopes {
                ensure!(
                    rows.iter().any(|(k, j)| self.applies(scope, k, j)
                        && self
                            .jp
                            .iter()
                            .flat_map(|re| re.find_iter(j))
                            .any(|m| words.iter().any(|w| w == m.as_str()))),
                    "{} restricted scope is invalid: {scope:?}",
                    r.doc
                );
            }
        }
        let stale: Vec<_> = self
            .overrides
            .values()
            .flatten()
            .filter(|r| !used.contains(&r.doc))
            .map(|r| format!("{} {}", r.doc, r.source))
            .collect();
        ensure!(
            stale.is_empty(),
            "scope invalid or overridden: {}",
            stale.join("、")
        );
        println!(
            "Japanese entries {}, translation restrictions {}, context rules {}, associated forms {}, source matches {hits}",
            self.rules.len(),
            self.bans.values().map(Vec::len).sum::<usize>() + self.restricted.len(),
            used.len(),
            self.groups.len()
        );
        Ok(())
    }
}
