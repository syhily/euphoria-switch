use super::*;

static COORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"s([0-9]+(?:[–~-]s?[0-9]+)?(?:、[0-9]+(?:[–~-][0-9]+)?)*)|pc([0-9]+(?:[–~-](?:pc)?[0-9]+)?(?:、(?:pc)?[0-9]+(?:[–~-](?:pc)?[0-9]+)?)*)",
    )
    .unwrap()
});

pub(super) fn coordinates(line: &str, mut owner: Option<u32>) -> BTreeMap<u32, BTreeSet<u32>> {
    let mut refs = BTreeMap::<u32, BTreeSet<u32>>::new();
    let plain = line.replace('`', "");
    for sentence in plain.split(['。', '；']) {
        let mut current = owner;
        for cap in COORD.captures_iter(sentence) {
            let start = cap.get(0).unwrap().start();
            let prefix = &sentence[..start];
            if prefix.as_bytes().last().is_some_and(u8::is_ascii_alphanumeric) {
                continue;
            }
            if let Some(scope) = cap.get(1) {
                let ids = numbers(&scope.as_str().replace('s', ""));
                current = ids
                    .last()
                    .copied()
                    .filter(|_| ids.len() == 1 || scope.as_str().contains('、'));
                // A cross-reference inside a sentence does not change the paragraph's subject.
                if owner.is_none() || prefix.trim_matches([' ', '-', '*']).is_empty() {
                    owner = current;
                }
                for id in ids {
                    refs.entry(id).or_default();
                }
            } else if let Some(id) = current {
                refs.entry(id).or_default().extend(numbers(&cap[2].replace("pc", "")));
            }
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
            ("scenes.md", [route, scope]) if section == "路线" => {
                for sid in numbers(scope) {
                    self.routes.insert(sid, route.to_string());
                }
                return;
            }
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
        let ids = numbers(&scope.replace('s', ""));
        if ids.is_empty() {
            return;
        }
        let id = format!("{file}:L{n}");
        let owner = ids.first().copied().filter(|_| ids.len() == 1 || kind == "sequence");
        let coords = coordinates(&body, owner);
        self.docs.insert(
            id.clone(),
            json!({"id":id,"title":title,"line":n,"path":format!("docs/translate/{file}"),
            "excerpt":body,"kind":kind,"scope":scope,"span":ids.len(),"section":section}),
        );
        for sid in ids {
            self.guides.entry(sid).or_default().push(id.clone());
            for pc in coords.get(&sid).into_iter().flatten() {
                self.refs
                    .entry(format!("word:s{sid}:pc{pc}"))
                    .or_default()
                    .push(id.clone());
            }
        }
    }
    fn voice_turns(&mut self, n: usize, name: &str, habit: &str, turns: &str) {
        let mut starts: Vec<_> = COORD
            .captures_iter(turns)
            .filter(|c| c.get(1).is_some())
            .map(|c| c.get(0).unwrap().start())
            .collect();
        starts.push(turns.len());
        for pair in starts.windows(2) {
            let excerpt = turns[pair[0]..pair[1]].trim_end_matches(['，', '；', '、', ' ']);
            for (sid, pcs) in coordinates(excerpt, None) {
                let id = format!("style-guide.md:L{n}:{}:s{sid}", pair[0]);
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
            .unwrap_or("其他剧情")
    }
    pub fn route(&self, sid: u32) -> &str {
        self.routes.get(&sid).map_or("其他", String::as_str)
    }
    pub fn has_guide(&self, sid: u32, kind: &str) -> bool {
        self.guides
            .get(&sid)
            .into_iter()
            .flatten()
            .any(|id| self.docs[id]["kind"] == kind)
    }
    pub fn emotional(&self, sid: u32) -> bool {
        self.has_guide(sid, "emotion")
    }
}
