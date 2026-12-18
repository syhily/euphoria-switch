use super::*;

#[derive(Default)]
pub struct Catalog {
    pub(super) rules: BTreeMap<String, Vec<Rule>>,
    pub(super) bans: BTreeMap<String, Vec<Rule>>,
    pub(super) exceptions: BTreeMap<String, Vec<String>>,
    pub(crate) landings: BTreeMap<String, Vec<(String, Rule)>>,
    pub(super) overrides: BTreeMap<String, Vec<Rule>>,
    pub(super) groups: BTreeMap<String, String>,
    pub(super) restricted: Vec<(Rule, Vec<String>, Vec<Scope>)>,
    pub(super) jp: Option<Regex>,
    pub(super) cn: Option<Regex>,
    pub(super) scenes: BTreeMap<u32, (String, String, bool)>,
}

impl Catalog {
    pub(super) fn applies(&self, scope: &Scope, key: &str, jp: &str) -> bool {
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
    pub(super) fn resolve<'a>(&'a self, word: &str, key: &str, jp: &str) -> Option<&'a Rule> {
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
    pub(super) fn group<'a>(&'a self, word: &'a str) -> &'a str {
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
