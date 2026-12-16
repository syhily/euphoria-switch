mod audit;
mod guidance;
mod inventory;
mod revisions;
mod scenes;
pub(super) mod schema;
mod voices;
use super::model::Scene;
use super::*;
use regex::Regex;
pub(super) use scenes::SceneInfo;
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::LazyLock;

pub(crate) const CONTRACTS: &str = "docs/translate/contracts";
pub(crate) fn legacy_files() -> impl Iterator<Item = String> {
    files()
        .filter(|n| !matches!(*n, "voices.md" | "checks.md"))
        .chain(["style-guide.md"])
        .map(|n| format!("docs/translate/{n}"))
}
fn source_path(name: &str) -> String {
    format!("{CONTRACTS}/{name}")
}
fn files() -> impl Iterator<Item = &'static str> {
    policy()["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap())
}

pub fn policy() -> &'static Value {
    static DATA: LazyLock<Value> =
        LazyLock::new(|| serde_json::from_str(include_str!("policy.json")).expect("review policy"));
    &DATA
}
#[derive(Default)]
pub struct Index {
    docs: BTreeMap<String, Value>,
    signals: audit::Signals,
    passes: Vec<String>,
    revisions: BTreeMap<String, String>,
    refs: BTreeMap<String, Vec<String>>,
    guides: BTreeMap<u32, Vec<String>>,
    voices: voices::Voices,
    examples: BTreeMap<String, Vec<Value>>,
    routes: BTreeMap<u32, String>,
    pub(super) scenes: BTreeMap<u32, SceneInfo>,
    pub(crate) links: Vec<scenes::SceneLink>,
    quotations: Vec<Quotation>,
    pub catalog: crate::terms::Catalog,
    pub(crate) contract: contract::Contract,
    sources: BTreeMap<String, String>,
}
struct Quotation {
    keys: Vec<String>,
    endpoints: Vec<String>,
    doc: String,
    text: String,
}
fn numbers(s: &str) -> Vec<u32> {
    static NUM: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"([0-9]+)(?:[–~-]([0-9]+))?").unwrap());
    let mut out = vec![];
    for cap in NUM.captures_iter(s) {
        if let Ok(first) = cap[1].parse::<u32>() {
            let last = cap
                .get(2)
                .and_then(|m| m.as_str().parse().ok())
                .unwrap_or(first);
            if last.saturating_sub(first) <= 1000 {
                out.extend(first..=last);
            }
        }
    }
    out
}
fn heading(line: &str) -> Option<(usize, &str)> {
    let (h, title) = line.split_once(' ')?;
    ((2..=4).contains(&h.len()) && h.bytes().all(|b| b == b'#')).then_some((h.len(), title.trim()))
}
impl Index {
    pub fn load(root: &Path) -> Result<Self> {
        let dir = root.join(CONTRACTS);
        let required = !cfg!(test) || dir.join("checks.md").exists();
        let mut sources = BTreeMap::new();
        for name in files() {
            let path = dir.join(name);
            if !required && !path.exists() {
                continue;
            }
            let raw = std::fs::read_to_string(&path)
                .with_context(|| format!("missing or unreadable contract {}", source_path(name)))?;
            sources.insert(source_path(name), raw.replace("\r\n", "\n"));
        }
        if required {
            for item in std::fs::read_dir(&dir)? {
                let name = item?.file_name();
                let name = name.to_string_lossy();
                ensure!(
                    !name.ends_with(".md") || files().any(|f| f == name),
                    "unregistered contract {CONTRACTS}/{name}; place freeform documents at the top level of docs/translate/"
                );
            }
            schema::validate(&sources)?;
        }
        Self::from_sources(sources)
    }
    pub(crate) fn load_baseline(root: &Path) -> Result<Self> {
        let dir = root.join(CONTRACTS);
        if dir.is_dir() {
            let mut sources = BTreeMap::new();
            for name in files() {
                let path = dir.join(name);
                if path.is_file() {
                    sources.insert(
                        source_path(name),
                        std::fs::read_to_string(&path)?.replace("\r\n", "\n"),
                    );
                }
            }
            return Self::from_sources(sources);
        }
        let mut sources = BTreeMap::new();
        for path in legacy_files() {
            sources.insert(
                path.clone(),
                std::fs::read_to_string(root.join(&path))?.replace("\r\n", "\n"),
            );
        }
        Self::from_sources(sources)
    }
    fn from_sources(mut sources: BTreeMap<String, String>) -> Result<Self> {
        let mut index = Self::default();
        let legacy = sources.contains_key("docs/translate/style-guide.md");
        if legacy {
            for name in files() {
                if let Some(raw) = sources.remove(&format!("docs/translate/{name}")) {
                    sources.insert(source_path(name), raw);
                }
            }
            let style = sources.remove("docs/translate/style-guide.md").unwrap();
            let (voices, checks) = style
                .split_once("## 机械检查契约")
                .context("historical version is missing mechanical check contract")?;
            sources.insert(
                source_path("voices.md"),
                voices.replace("style-guide.", "voices."),
            );
            sources.insert(
                source_path("checks.md"),
                format!("## 机械检查契约{checks}")
                    .replace("style-guide.checks", "checks.mechanical"),
            );
        }
        let required = sources.contains_key(&source_path("checks.md"));
        for name in files() {
            if let Some(raw) = sources.get(&source_path(name)).map(String::as_str) {
                if matches!(name, "glossary.md" | "terminology.md") {
                    index.catalog.parse(name, raw)?;
                }
                if name == "scenes.md" {
                    index.parse_scenes(raw)?;
                }
                if matches!(name, "voices.md" | "voice-decisions.md") {
                    index.parse_voices(name, raw)?;
                }
                index.parse(name, raw);
            }
        }
        if required {
            ensure!(
                !index.scenes.is_empty(),
                "scenes.md is missing segment index"
            );
        }
        let contract = index
            .sources
            .get(&source_path("checks.md"))
            .map(String::as_str);
        if let Some(raw) = contract {
            index.contract.parse(raw)?;
        } else {
            #[cfg(not(test))]
            bail!("checks.md is missing mechanical check contract");
            #[cfg(test)]
            index.contract.parse(include_str!(
                "../../../../../docs/translate/contracts/checks.md"
            ))?;
        }
        for (id, spec) in index.contract.specs() {
            if let Some(raw) = contract {
                let n = spec.doc.split_once(":L").unwrap().1.parse::<usize>()?;
                if let Some(line) = raw.lines().nth(n - 1) {
                    index.docs.insert(
                        spec.doc.clone(),
                        json!({"id":spec.doc,"path":source_path("checks.md"),"line":n,"title":id,"excerpt":line}),
                    );
                }
            }
        }
        let scenes = index
            .scenes
            .iter()
            .map(|(&id, info)| {
                (
                    id,
                    (
                        index.route(id).to_owned(),
                        index.stage(id).to_owned(),
                        info.h > 0 || index.has_guide(id, "key"),
                    ),
                )
            })
            .collect();
        index.catalog.compile(scenes)?;
        index.signals(required)?;
        if required && !legacy {
            index.review_prompts()?;
        }
        Ok(index)
    }
    pub fn metadata(&self) -> Value {
        let mut data = policy().clone();
        let map = data.as_object_mut().unwrap();
        map.insert("sources".into(), json!(self.sources));
        for k in ["rules", "files"] {
            map.remove(k);
        }
        data["contractRules"] = json!(self
            .contract
            .specs()
            .filter_map(|(id, s)| s.block.then_some(id))
            .collect::<Vec<_>>());
        data["passes"] = json!(self.passes);
        data["documents"] = json!(self.docs);
        data["revisions"] = json!(self.revisions);
        data
    }
    fn parse(&mut self, file: &str, raw: &str) {
        static EXAMPLE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"word:s([0-9]+):pc([0-9]+(?:[–~-](?:pc)?[0-9]+)?)").unwrap()
        });
        let mut owner = None;
        let path = source_path(file);
        self.revisions.insert(path.clone(), hash(raw.as_bytes()));
        self.sources.insert(path.clone(), raw.to_owned());
        let lines: Vec<_> = raw.lines().collect();
        let mut section = "";
        let mut title = "";
        for (pos, raw_line) in lines.iter().enumerate() {
            let n = pos + 1;
            let line = raw_line.trim();
            if let Some((level, t)) = heading(raw_line) {
                if level == 2 {
                    section = t;
                }
                title = t;
                let scope = guidance::coordinates(t, None);
                owner = (scope.len() == 1).then(|| *scope.keys().next().unwrap());
                let section_id = format!("{file}:{n}");

                let content = lines[n..]
                    .iter()
                    .take_while(|l| !heading(l).is_some_and(|(h, _)| h <= level))
                    .map(|l| l.trim())
                    .filter(|l| !l.starts_with("<!-- yu:"))
                    .filter(|l| {
                        !l.is_empty()
                            && !(l.starts_with('|')
                                && l.trim_matches(['|', '-', ':', ' ']).is_empty())
                    })
                    .take(9)
                    .collect::<Vec<_>>()
                    .join("\n");
                let mut excerpt: String = content.chars().take(720).collect();
                if excerpt.len() < content.len() {
                    excerpt.push('…');
                }
                self.docs.insert(
                    section_id.clone(),
                    json!({"id":section_id,"title":t,"line":n,"path":path,"excerpt":excerpt}),
                );
            }
            if line.starts_with("<!-- yu:") {
                continue;
            }
            if (title.is_empty() && !matches!(file, "glossary.md" | "terminology.md"))
                || line.is_empty()
                || matches!(file, "checks.md" | "scenes.md" | "voice-decisions.md")
                || (file == "voices.md" && section == "主要角色")
            {
                continue;
            }
            let id = format!("{file}:L{n}");
            if file == "h-scene-review.md" {
                if line.starts_with('|') {
                    self.guide_row(file, section, n, line);
                }
                continue;
            }
            if file == "examples.md" && raw_line.starts_with("  ") {
                continue;
            }
            if file == "examples.md" && title == "反例（构造）" && line.starts_with("> ") {
                self.signals
                    .negative
                    .push((id.clone(), line[2..].trim().into()));
                self.docs.insert(
                    id.clone(),
                    json!({"id":id,"title":title,"line":n,"path":path,"excerpt":line}),
                );
            }
            let mut refs = BTreeSet::new();
            for (sid, pcs) in guidance::coordinates(line, owner)
                .into_iter()
                .filter(|_| file != "terminology.md")
            {
                if pcs.is_empty() {
                    refs.insert(format!("s{sid}"));
                } else {
                    refs.extend(pcs.into_iter().map(|pc| format!("word:s{sid}:pc{pc}")));
                }
            }
            let term = matches!(file, "glossary.md" | "terminology.md") && line.starts_with('|');
            if refs.is_empty() && !term {
                continue;
            }
            let mut excerpt = line.to_owned();
            if file == "examples.md" && line.starts_with("- `") {
                let body: Vec<_> = lines[n..]
                    .iter()
                    .take_while(|l| l.starts_with("  "))
                    .map(|s| s.trim())
                    .collect();
                for item in &lines[n..n + body.len()] {
                    excerpt.push('\n');
                    excerpt.push_str(item);
                }
                if title == "正例" {
                    let mut keys = vec![];
                    let mut endpoints = vec![];
                    for c in EXAMPLE.captures_iter(&line.replace('`', "")) {
                        let pcs = numbers(&c[2].replace("pc", ""));
                        for (i, pc) in pcs.iter().enumerate() {
                            let key = format!("word:s{}:pc{pc}", &c[1]);
                            if i == 0 || i + 1 == pcs.len() {
                                endpoints.push(key.clone());
                            }
                            keys.push(key);
                        }
                    }
                    let text = body
                        .iter()
                        .filter_map(|l| l.strip_prefix('>').map(str::trim))
                        .collect::<Vec<_>>();
                    if let Some(key) = keys.first().filter(|_| !text.is_empty()) {
                        let reason = body
                            .iter()
                            .find_map(|l| l.strip_prefix("——"))
                            .unwrap_or("")
                            .trim();
                        self.examples.entry(section.into()).or_default().push(json!({
                            "key":key, "keys":keys, "text":text.join("\n"), "reason":reason, "doc":id
                        }));
                        self.quotations.push(Quotation {
                            keys,
                            endpoints,
                            doc: id.clone(),
                            text: text.concat(),
                        });
                    }
                }
            }
            self.docs.insert(
                id.clone(),
                json!({"id":id,"title":title,"line":n,"path":path,"excerpt":excerpt.trim()}),
            );
            for k in refs {
                self.refs.entry(k).or_default().push(id.clone());
            }
        }
    }
    pub fn approved_rows(&self, current: &BTreeMap<&str, (usize, &str)>) -> BTreeSet<usize> {
        self.examples_check(current).0
    }
    pub(crate) fn examples_check(
        &self,
        current: &BTreeMap<&str, (usize, &str)>,
    ) -> (BTreeSet<usize>, BTreeMap<String, String>) {
        let mut result = BTreeSet::new();
        let mut issues = BTreeMap::new();
        for Quotation {
            keys,
            endpoints,
            text: quote,
            doc,
        } in &self.quotations
        {
            if !endpoints.iter().all(|k| current.contains_key(k.as_str())) {
                continue;
            }
            let rows: Vec<_> = keys
                .iter()
                .filter_map(|k| current.get(k.as_str()))
                .collect();
            let mut pending = String::new();
            for (_, text) in &rows {
                pending.push_str(text);
                if pending == *quote {
                    pending.clear();
                }
            }
            if pending.is_empty() && !quote.is_empty() {
                result.extend(rows.into_iter().map(|(i, _)| *i));
            } else {
                issues.insert(
                    keys[0].clone(),
                    format!("{doc} positive examples do not match body"),
                );
            }
        }
        for (doc, text) in &self.signals.negative {
            for (key, (_, value)) in current {
                if value.contains(text) {
                    issues.insert(
                        key.to_string(),
                        format!("{doc} body matches a constructed counterexample"),
                    );
                }
            }
        }
        (result, issues)
    }
    pub fn references(&self, id: &str) -> &[String] {
        self.refs.get(id).map_or(&[], Vec::as_slice)
    }
    pub fn cards(
        &self,
        scene: &Scene,
        key: &str,
        before: Option<&str>,
        after: Option<&str>,
        include_refs: bool,
    ) -> Vec<Value> {
        let jp = scene.jp.get(key).map_or("", String::as_str);
        let a = before
            .map(|t| self.contract.check(key, t, jp))
            .unwrap_or_default();
        let b = if before == after {
            a.clone()
        } else {
            after
                .map(|t| self.contract.check(key, t, jp))
                .unwrap_or_default()
        };
        let mut cards = vec![];
        for rule in a.keys().chain(b.keys()).copied().collect::<BTreeSet<_>>() {
            let spec = b.get(rule).or(a.get(rule)).unwrap();
            let status = match (a.contains_key(rule), b.contains_key(rule)) {
                (true, true) => "both",
                (true, false) => "fixed",
                _ => "introduced",
            };
            let detail =
                |value: Option<&str>| value.map(|s| s.chars().take(50).collect::<String>());
            cards.push(json!({"id":quality::id(&scene.id,key,rule),"kind":"qa","rule":rule,"title":spec.title,"action":spec.action,"severity":if spec.block{"hard"}else{"review"},"status":status,"before":detail(before.filter(|_|a.contains_key(rule))),"after":detail(after.filter(|_|b.contains_key(rule))),"doc":spec.doc}));
        }
        let findings = |text: Option<&str>| {
            text.into_iter()
                .flat_map(|cn| self.catalog.evaluate(key, jp, cn))
                .map(|f| (f.id(), f))
                .collect::<BTreeMap<_, _>>()
        };
        let prior = findings(before);
        let next = if before == after {
            prior.clone()
        } else {
            findings(after)
        };
        for id in prior.keys().chain(next.keys()).collect::<BTreeSet<_>>() {
            let f = next.get(id).or_else(|| prior.get(id)).unwrap();
            let old = prior.get(id).is_some_and(|v| v.violation);
            let new = next.get(id).is_some_and(|v| v.violation);
            let blocking = f.level.blocking() && (old || new);
            let status = if blocking {
                match (old, new) {
                    (true, true) => "both",
                    (true, false) => "fixed",
                    _ => "introduced",
                }
            } else if new {
                "review"
            } else {
                "reference"
            };
            let short = |v: Option<&str>| v.map(|s| s.chars().take(60).collect::<String>());
            let rule = if f.level == crate::terms::Level::Hard {
                "jp_term"
            } else {
                "term_required"
            };
            cards.push(json!({"id":quality::id(&scene.id,key,id),"rule":rule,"kind":if blocking{"qa"}else{"term"},"title":f.message(),"level":f.level.name(),"beforeVerdict":prior.get(id).map(|v|v.verdict),"afterVerdict":next.get(id).map(|v|v.verdict),"reason":f.reason,"ruleId":id,"severity":if blocking{"hard"}else{"reference"},"status":status,"before":short(before.filter(|_|blocking&&old)),"after":short(after.filter(|_|blocking&&new)),"source":f.source,"expected":f.expected,"doc":f.doc}));
        }
        if include_refs {
            let mut refs = self.references(key).iter().collect::<BTreeSet<_>>();
            if let ["choice" | "literal", sid, pc, ..] =
                key.split(':').collect::<Vec<_>>().as_slice()
            {
                refs.extend(self.references(&format!("word:{sid}:{pc}")));
                refs.extend(self.references(sid));
            }
            refs.extend(self.recommended(jp));
            for doc in refs {
                if cards.iter().any(|c| c["doc"] == doc.as_str()) {
                    continue;
                }
                let kind = match self.docs[doc]["kind"].as_str() {
                    Some("key" | "emotion") => "focus",
                    Some("voice") => "voice",
                    Some("sequence") => "sequence",
                    Some("link") => "link",
                    _ if doc.starts_with("examples.md:") => "example",
                    _ => "decision",
                };
                cards.push(json!({"id":format!("doc:{key}:{doc}"),"kind":kind,"title":self.docs[doc]["title"],"severity":"reference","status":"reference","doc":doc}));
            }
        }
        cards
    }
}
