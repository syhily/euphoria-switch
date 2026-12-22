use std::collections::BTreeMap;
use std::collections::BTreeSet;

use serde_json::Value;
use serde_json::json;

use crate::review::documents::Quotation;
use crate::review::documents::index::Index;
use crate::review::model::Scene;
use crate::review::quality;

impl Index {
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
            } else {
                issues.insert(keys[0].clone(), format!("{doc} positive examples do not match body"));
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
        let a = before.map_or_default(|t| self.contract.check(key, t, jp));
        let b = if before == after {
            a.clone()
        } else {
            after.map_or_default(|t| self.contract.check(key, t, jp))
        };
        let mut cards = vec![];
        for rule in a.keys().chain(b.keys()).copied().collect::<BTreeSet<_>>() {
            let Some(spec) = b.get(rule).or_else(|| a.get(rule)) else {
                continue;
            };
            let status = match (a.contains_key(rule), b.contains_key(rule)) {
                (true, true) => "both",
                (true, false) => "fixed",
                _ => "introduced",
            };
            let detail = |value: Option<&str>| value.map(|s| s.chars().take(50).collect::<String>());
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
            let Some(f) = next.get(id).or_else(|| prior.get(id)) else {
                continue;
            };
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
            if let ["choice" | "literal", sid, pc, ..] = key.split(':').collect::<Vec<_>>().as_slice() {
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
