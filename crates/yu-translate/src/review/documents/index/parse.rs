use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::json;

use crate::review::documents::Quotation;
use crate::review::documents::guidance;
use crate::review::documents::heading;
use crate::review::documents::index::Index;
use crate::review::documents::numbers;
use crate::review::documents::source_path;
use crate::review::hash;

impl Index {
    pub(crate) fn parse(&mut self, file: &str, raw: &str) {
        static EXAMPLE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"word:s([0-9]+):pc([0-9]+(?:[–~-](?:pc)?[0-9]+)?)").expect("static regex pattern is valid")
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
                owner = if scope.len() == 1 {
                    scope.keys().next().copied()
                } else {
                    None
                };
                let section_id = format!("{file}:{n}");

                let content = lines[n..]
                    .iter()
                    .take_while(|l| !heading(l).is_some_and(|(h, _)| h <= level))
                    .map(|l| l.trim())
                    .filter(|l| !l.starts_with("<!-- yu:"))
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
                self.signals.negative.push((id.clone(), line[2..].trim().into()));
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
                        let reason = body.iter().find_map(|l| l.strip_prefix("——")).unwrap_or("").trim();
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
}
