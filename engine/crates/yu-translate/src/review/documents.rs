mod guidance;
use super::{model::Scene, *};
use regex::Regex;
use std::{
    collections::{BTreeSet, HashSet},
    path::Path,
    sync::LazyLock,
};

pub fn policy() -> &'static Value {
    static DATA: LazyLock<Value> =
        LazyLock::new(|| serde_json::from_str(include_str!("policy.json")).expect("review policy"));
    &DATA
}
#[derive(Default)]
pub struct Index {
    docs: BTreeMap<String, Value>,
    sections: BTreeMap<String, String>,
    revisions: BTreeMap<String, String>,
    refs: BTreeMap<String, Vec<String>>,
    guides: BTreeMap<u32, Vec<String>>,
    voices: BTreeMap<String, (String, String)>,
    examples: BTreeMap<String, Vec<Value>>,
    routes: BTreeMap<u32, String>,
    quotations: Vec<Quotation>,
    pub terms: Vec<Value>,
    h_terms: Vec<Value>,
    matcher: Option<Regex>,
    sources: BTreeMap<String, String>,
    lookup: BTreeMap<String, Vec<usize>>,
}
struct Quotation {
    keys: Vec<String>,
    endpoints: Vec<String>,
    text: String,
}
fn numbers(s: &str) -> Vec<u32> {
    static NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([0-9]+)(?:[–~-]([0-9]+))?").unwrap());
    let mut out = vec![];
    for cap in NUM.captures_iter(s) {
        if let Ok(first) = cap[1].parse::<u32>() {
            let last = cap.get(2).and_then(|m| m.as_str().parse().ok()).unwrap_or(first);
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
        let mut index = Self::default();
        for file in policy()["files"].as_array().unwrap() {
            let name = file.as_str().unwrap();
            let path = root.join("docs/translate").join(name);
            if path.exists() {
                let raw = std::fs::read_to_string(path)?.replace("\r\n", "\n");
                index.parse(name, &raw);
            }
        }
        let mut sources: Vec<_> = index.lookup.keys().collect();
        sources.sort_by_key(|s| std::cmp::Reverse(s.chars().count()));
        if !sources.is_empty() {
            index.matcher = Some(Regex::new(
                &sources.iter().map(|x| regex::escape(x)).collect::<Vec<_>>().join("|"),
            )?);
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
        data["documents"] = json!(self.docs);
        data["revisions"] = json!(self.revisions);
        data
    }
    fn parse(&mut self, file: &str, raw: &str) {
        static EXAMPLE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"word:s([0-9]+):pc([0-9]+(?:[–~-](?:pc)?[0-9]+)?)").unwrap());
        let mut owner = None;
        let path = format!("docs/translate/{file}");
        self.revisions.insert(path.clone(), hash(raw.as_bytes()));
        self.sources.insert(path.clone(), raw.to_owned());
        let lines: Vec<_> = raw.lines().collect();
        let mut section = "";
        let mut title = "";
        let mut section_id = String::new();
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
                section_id = format!("{file}:{n}");
                self.sections.entry(t.into()).or_insert_with(|| section_id.clone());
                let content = lines[n..]
                    .iter()
                    .take_while(|l| !heading(l).is_some_and(|(h, _)| h <= level))
                    .map(|l| l.trim())
                    .filter(|l| {
                        !l.is_empty() && !(l.starts_with('|') && l.trim_matches(['|', '-', ':', ' ']).is_empty())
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
            if title.is_empty() || line.is_empty() || file == "README.md" {
                continue;
            }
            let id = format!("{file}:L{n}");
            if file == "style-guide.md" && section == "主要角色" {
                if let Some((name, body)) = line.strip_prefix("- **").and_then(|s| s.split_once("**：")) {
                    self.voices.insert(name.into(), (body.into(), section_id.clone()));
                }
            }
            if matches!(file, "scenes.md" | "h-scene-review.md")
                || (file == "style-guide.md" && section.starts_with("角色口吻与转折") && line.starts_with('|'))
            {
                if line.starts_with('|') {
                    self.guide_row(file, if file == "scenes.md" { title } else { section }, n, line);
                }
                continue;
            }
            if file == "examples.md" && raw_line.starts_with("  ") {
                continue;
            }
            let mut refs = BTreeSet::new();
            for (sid, pcs) in guidance::coordinates(line, owner) {
                if pcs.is_empty() {
                    refs.insert(format!("s{sid}"));
                } else {
                    refs.extend(pcs.into_iter().map(|pc| format!("word:s{sid}:pc{pc}")));
                }
            }
            let term = file == "glossary.md" && self.glossary(section, line, &id);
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
                        let reason = body.iter().find_map(|l| l.strip_prefix("——")).unwrap_or("").trim();
                        self.examples.entry(section.into()).or_default().push(json!({
                            "key":key, "keys":keys, "text":text.join("\n"), "reason":reason, "doc":id
                        }));
                        self.quotations.push(Quotation {
                            keys,
                            endpoints,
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
    fn glossary(&mut self, section: &str, line: &str, doc: &str) -> bool {
        if !line.starts_with('|')
            || !matches!(
                section,
                "角色与学校" | "称呼" | "游戏机制与播报" | "剧情、地点与道具" | "H 场景口语化用词"
            )
        {
            return false;
        }
        let mut cells = line.trim_matches('|').split('|').map(|s| s.trim().trim_matches('`'));
        let (Some(src), Some(dest)) = (cells.next(), cells.next()) else {
            return false;
        };
        if matches!(src, "日文" | "原文" | "书面／学术词") || src.trim_matches(['-', ':', ' ']).is_empty() {
            return false;
        }
        let sources = if src.starts_with('≪') {
            vec![src]
        } else {
            src.split('／').collect()
        };
        if src.contains('＋') {
            return true;
        }
        let translated = section.starts_with("H ") && cells.next() == Some("译文");
        let dest = dest.split(['。', '；']).next().unwrap_or_default();
        let targets: Vec<_> = dest.split('／').collect();
        for (i, s) in sources.iter().enumerate() {
            let source = s.split('（').next().unwrap().trim().trim_matches('`');
            if source.is_empty() {
                continue;
            }
            let expected = if sources.len() == targets.len() {
                targets[i]
            } else {
                dest
            };
            let value = json!({"source":source,"expected":expected,"doc":doc});
            if translated {
                self.h_terms.push(value);
            } else {
                self.lookup.entry(source.to_owned()).or_default().push(self.terms.len());
                self.terms.push(value);
            }
        }
        true
    }
    pub fn record_index(&mut self, tsv: &str) {
        self.revisions
            .insert("docs/translate/scene-index.tsv".into(), hash(tsv.as_bytes()));
    }
    pub fn approved_rows(&self, current: &BTreeMap<&str, (usize, &str)>) -> BTreeSet<usize> {
        let mut result = BTreeSet::new();
        for Quotation {
            keys,
            endpoints,
            text: quote,
        } in &self.quotations
        {
            // Script commands between two quoted PCs need not have a text row.
            if !endpoints.iter().all(|k| current.contains_key(k.as_str())) {
                continue;
            }
            let rows: Vec<_> = keys.iter().filter_map(|k| current.get(k.as_str())).collect();
            let mut pending = String::new();
            for (_, text) in &rows {
                pending.push_str(text);
                if pending == *quote {
                    pending.clear();
                }
            }
            if pending.is_empty() && !quote.is_empty() {
                result.extend(rows.into_iter().map(|(i, _)| *i));
            }
        }
        result
    }
    pub fn voices(&self, speakers: &str, sid: &str) -> Vec<Value> {
        let names: Vec<_> = speakers.split(['、', '／', ',', '，', ' ']).collect();
        let mut result = vec![];
        let prefix = format!("word:{sid}:");
        for name in self.voices.keys().chain(self.examples.keys()).collect::<BTreeSet<_>>() {
            if !names.contains(&name.as_str()) {
                continue;
            }
            let voice = self.voices.get(name);
            let mut examples: Vec<_> = self.examples.get(name).into_iter().flatten().collect();
            examples.sort_by_key(|e| {
                !e["keys"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|k| k.as_str().unwrap().starts_with(&prefix))
            });
            examples.truncate(3);
            result.push(json!({"character":name,"summary":voice.map_or("请回到角色声线章节审校。",|v|v.0.as_str()),"doc":voice.map(|v|&v.1),"examples":examples}));
        }
        result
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
        static SIMPLE: LazyLock<Regex> = LazyLock::new(|| Regex::new("^[一-鿿A-Za-z0-9“”‘’· -]{1,16}$").unwrap());
        let jp = scene.jp.get(key).map_or("", String::as_str);
        let a = before.map(|t| quality::issues(t, jp)).unwrap_or_default();
        let b = after.map(|t| quality::issues(t, jp)).unwrap_or_default();
        let mut cards = vec![];
        for rule in a.keys().chain(b.keys()).copied().collect::<BTreeSet<_>>() {
            let meta = &policy()["rules"][rule];
            let doc = self.sections.get(meta[1].as_str().unwrap_or("输出契约"));
            let status = match (a.contains_key(rule), b.contains_key(rule)) {
                (true, true) => "both",
                (true, false) => "fixed",
                _ => "introduced",
            };
            let detail = |value: Option<&str>| value.map(|s| s.chars().take(50).collect::<String>());
            cards.push(json!({"id":quality::id(&scene.id,key,rule),"kind":"qa","rule":rule,"title":meta[0].as_str().unwrap_or("译文不能为空"),"severity":b.get(rule).or(a.get(rule)),"status":status,"before":detail(before.filter(|_|a.contains_key(rule))),"after":detail(after.filter(|_|b.contains_key(rule))),"doc":doc}));
        }
        let mut seen = HashSet::new();
        if let Some(re) = &self.matcher {
            for m in re.find_iter(jp) {
                let src = m.as_str();
                if !seen.insert(src) {
                    continue;
                }
                for &index in &self.lookup[src] {
                    let t = &self.terms[index];
                    let expected = t["expected"].as_str().unwrap();
                    let trend = if SIMPLE.is_match(expected) {
                        match (
                            before.unwrap_or("").contains(expected),
                            after.unwrap_or("").contains(expected),
                        ) {
                            (true, false) => Some("introduced"),
                            (false, true) => Some("fixed"),
                            _ => None,
                        }
                    } else {
                        None
                    };
                    let doc = t["doc"].as_str().unwrap();
                    cards.push(json!({"id":format!("term:{key}:{src}:{doc}"),"kind":"term","title":format!("术语：{src}"),"severity":"reference","status":"review","trend":trend,"source":src,"expected":expected,"doc":doc}));
                }
            }
        }
        if scene.h > 0
            || scene
                .id
                .strip_prefix('s')
                .and_then(|s| s.parse().ok())
                .is_some_and(|n| self.has_guide(n, "key"))
        {
            for term in &self.h_terms {
                let src = term["source"].as_str().unwrap();
                let old = before.filter(|s| s.contains(src)).map(|_| src);
                let new = after.filter(|s| s.contains(src)).map(|_| src);
                if old.is_some() || new.is_some() {
                    cards.push(json!({"id":format!("term:{key}:{src}"),"kind":"term","title":format!("H 用词：{src}"),"severity":"reference","status":"review","source":src,"before":old,"after":new,"expected":term["expected"],"doc":term["doc"]}));
                }
            }
        }
        if include_refs {
            let mut refs = self.references(key).iter().collect::<BTreeSet<_>>();
            if let ["choice" | "literal", sid, pc, ..] = key.split(':').collect::<Vec<_>>().as_slice() {
                refs.extend(self.references(&format!("word:{sid}:{pc}")));
                refs.extend(self.references(sid));
            }
            for doc in refs {
                if cards.iter().any(|c| c["doc"] == doc.as_str()) {
                    continue;
                }
                let kind = match self.docs[doc]["kind"].as_str() {
                    Some("key" | "emotion") => "focus",
                    Some("voice") => "voice",
                    Some("sequence") => "sequence",
                    _ if doc.starts_with("examples.md:") => "example",
                    _ => "decision",
                };
                cards.push(json!({"id":format!("doc:{key}:{doc}"),"kind":kind,"title":self.docs[doc]["title"],"severity":"reference","status":"reference","doc":doc}));
            }
        }
        cards
    }
}
