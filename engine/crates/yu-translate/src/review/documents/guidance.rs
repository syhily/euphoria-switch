use super::*;

static COORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"s([0-9]+)(?:[–~-]s?([0-9]+))?|pc([0-9]+(?:[–~-](?:pc)?[0-9]+)?(?:、(?:pc)?[0-9]+(?:[–~-](?:pc)?[0-9]+)?)*)",
    )
    .unwrap()
});

// A bare pc belongs to the last explicit scene, or a single-scene row. Never fan it out across a range.
pub(super) fn coordinates(line: &str, owner: Option<u32>) -> BTreeMap<u32, BTreeSet<u32>> {
    let mut refs = BTreeMap::<u32, BTreeSet<u32>>::new();
    let mut current = owner;
    for cap in COORD.captures_iter(line) {
        let start = cap.get(0).unwrap().start();
        if start > 0 && line.as_bytes()[start - 1].is_ascii_alphanumeric() {
            continue;
        }
        if cap.get(1).is_some() {
            let ids = numbers(&cap[0].replace('s', ""));
            current = ids.first().copied().filter(|_| ids.len() == 1);
            for id in ids {
                refs.entry(id).or_default();
            }
        } else if let Some(id) = current {
            refs.entry(id).or_default().extend(numbers(&cap[3].replace("pc", "")));
        }
    }
    refs
}

impl Index {
    pub(super) fn guide_row(&mut self, file: &str, section: &str, n: usize, line: &str) {
        let cells: Vec<_> = line
            .trim_matches('|')
            .split('|')
            .map(|s| s.trim().trim_matches('`'))
            .collect();
        let (kind, scope, title, body) = match (file, cells.as_slice()) {
            ("scenes.md", [stage, scope, event, note]) => {
                ("stage", *scope, stage.to_string(), format!("{event}。{note}"))
            }
            ("scenes.md", [scope, cast, event, _, _, note]) => {
                ("key", *scope, format!("{cast} · {event}"), note.to_string())
            }
            ("scenes.md", [scope, event, note]) => ("emotion", *scope, event.to_string(), note.to_string()),
            ("h-scene-review.md", [scope, note]) => ("sequence", *scope, section.to_string(), note.to_string()),
            ("style-guide.md", [name, habit, turns]) if section.starts_with("角色口吻与转折") => {
                self.voice_turns(n, name, habit, turns);
                return;
            }
            _ => return,
        };
        let ids = numbers(scope);
        if ids.is_empty() {
            return;
        }
        let id = format!("{file}:L{n}");
        let owner = ids.first().copied().filter(|_| ids.len() == 1);
        let coords = coordinates(&body, owner);
        self.docs.insert(
            id.clone(),
            json!({"id":id,"title":title,"line":n,"path":format!("docs/translate/{file}"),
            "excerpt":body,"kind":kind,"scope":scope,"span":ids.len(),"section":section}),
        );
        for sid in ids {
            self.guides.entry(sid).or_default().push(id.clone());
            if matches!(kind, "key" | "emotion") {
                for pc in coords.get(&sid).into_iter().flatten() {
                    self.refs
                        .entry(format!("word:s{sid}:pc{pc}"))
                        .or_default()
                        .push(id.clone());
                }
            }
        }
    }
    fn voice_turns(&mut self, n: usize, name: &str, habit: &str, turns: &str) {
        static SCENE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"s[0-9]+").unwrap());
        let mut starts: Vec<_> = SCENE.find_iter(turns).map(|m| m.start()).collect();
        starts.push(turns.len());
        for pair in starts.windows(2) {
            let excerpt = turns[pair[0]..pair[1]].trim_end_matches(['，', '；', '、', ' ']);
            for (sid, pcs) in coordinates(excerpt, None) {
                let id = format!("style-guide.md:L{n}:{}", pair[0]);
                self.docs.insert(
                    id.clone(),
                    json!({"id":id,"title":name,"line":n,"path":"docs/translate/style-guide.md",
                    "kind":"voice","excerpt":excerpt,"habit":habit,"scope":format!("s{sid}")}),
                );
                self.guides.entry(sid).or_default().push(id.clone());
                for pc in pcs {
                    self.refs
                        .entry(format!("word:s{sid}:pc{pc}"))
                        .or_default()
                        .push(id.clone());
                }
            }
        }
    }
    pub fn guides(&self, sid: u32) -> Vec<&String> {
        let mut ids: Vec<_> = self.guides.get(&sid).into_iter().flatten().collect();
        ids.sort_by_key(|id| {
            let doc = &self.docs[*id];
            let priority = match doc["kind"].as_str() {
                Some("key" | "emotion") => 0,
                Some("stage") => 1,
                Some("voice") => 2,
                _ => 3,
            };
            (priority, doc["span"].as_u64().unwrap_or_default())
        });
        ids
    }
    pub fn stage(&self, sid: u32) -> &str {
        self.guides(sid)
            .into_iter()
            .map(|id| &self.docs[id])
            .find(|doc| doc["kind"] == "stage")
            .and_then(|doc| doc["title"].as_str())
            .unwrap_or_else(|| model::stage(sid))
    }
    pub fn has_guide(&self, sid: u32, kind: &str) -> bool {
        self.guides
            .get(&sid)
            .into_iter()
            .flatten()
            .any(|id| self.docs[id]["kind"] == kind)
    }
    pub fn emotional(&self, sid: u32) -> bool {
        if self.revisions.contains_key("docs/translate/scenes.md") {
            self.has_guide(sid, "emotion")
        } else {
            model::emotional(sid)
        }
    }
}
