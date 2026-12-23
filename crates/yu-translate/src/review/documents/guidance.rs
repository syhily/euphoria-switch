use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::json;

use crate::review::documents::Index;
use crate::review::documents::numbers;
use crate::review::documents::source_path;

static COORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"s([0-9]+(?:[–~-]s?[0-9]+)?(?:、[0-9]+(?:[–~-][0-9]+)?)*)|pc([0-9]+(?:[–~-](?:pc)?[0-9]+)?(?:、(?:pc)?[0-9]+(?:[–~-](?:pc)?[0-9]+)?)*)",
    )
    .expect("static regex pattern is valid")
});

pub(super) fn coordinates(line: &str, mut owner: Option<u32>) -> BTreeMap<u32, BTreeSet<u32>> {
    let mut refs = BTreeMap::<u32, BTreeSet<u32>>::new();
    let plain = line.replace('`', "");
    for sentence in plain.split(['。', '；']) {
        let mut current = owner;
        for cap in COORD.captures_iter(sentence) {
            let Some(first) = cap.get(0) else {
                continue;
            };
            let start = first.start();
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
            ("scenes.md", [scope, "H", event, note]) => ("key", *scope, event.to_string(), note.to_string()),
            ("scenes.md", [scope, "情感", event, note]) => ("emotion", *scope, event.to_string(), note.to_string()),
            ("scenes.md", [stage, scope, event, note]) => {
                ("stage", *scope, stage.to_string(), format!("{event}。{note}"))
            }
            ("h-scene-review.md", [scope, note]) => ("sequence", *scope, section.to_string(), note.to_string()),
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
            json!({"id":id,"title":title,"line":n,"path":source_path(file),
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
    pub fn guides(&self, sid: u32) -> Vec<&String> {
        let mut ids: Vec<_> = self.guides.get(&sid).into_iter().flatten().collect();
        ids.sort_by_key(|id| {
            let doc = &self.docs[*id];
            let priority = match doc["kind"].as_str() {
                Some("key" | "emotion") => 0,
                Some("stage") => 1,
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
    pub(crate) fn is_h_scene(&self, sid: u32) -> bool {
        self.has_guide(sid, "key")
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
