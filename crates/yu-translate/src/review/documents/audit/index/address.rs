use std::collections::BTreeMap;
use std::collections::BTreeSet;

use serde_json::Value;
use serde_json::json;

use crate::review::documents::Index;
use crate::review::key;

impl Index {
    pub fn addresses(&self, rows: &[Value], jp: &BTreeMap<String, String>) -> BTreeMap<String, Vec<Value>> {
        let mut recent = BTreeMap::<&str, (usize, &str)>::new();
        let mut result = BTreeMap::<String, Vec<Value>>::new();
        let mut last = None;
        let mut speaker = None;
        for (i, row) in rows.iter().enumerate() {
            let k = key(row);
            let sid = k.split(':').nth(1);
            let line = row["line"].as_u64();
            if last.map(|(s, _)| s) != Some(sid) {
                recent.clear();
            }
            let j = jp.get(k).map_or("", String::as_str);
            let labels = self.speaker_names(j);
            let new_line = line.is_none() || last != Some((sid, line));
            if new_line || !labels.is_empty() {
                speaker = if let [who] = labels.as_slice() {
                    Some(*who)
                } else {
                    None
                };
            }
            last = Some((sid, line));
            let Some(who) = speaker else { continue };
            let body = if labels.is_empty() {
                j
            } else {
                j.split_once(['「', '『', '（']).map_or(j, |p| p.1)
            };
            let mut seen = BTreeSet::new();
            for word in self.catalog.matches(body) {
                if !seen.insert(word) {
                    continue;
                }
                let Some(doc) = self.signals.addresses.get(&(who.into(), word.into())) else {
                    continue;
                };
                let turn = self
                    .references(k)
                    .iter()
                    .any(|d| self.docs[d]["category"] == "转折" && self.docs[d]["character"] == who);
                if turn || self.catalog.scoped(word, k, j) {
                    recent.remove(doc.as_str());
                    continue;
                }
                let prev = recent
                    .insert(doc, (i, k))
                    .filter(|(p, _)| i - p <= 12)
                    .map(|(_, key)| key);
                result
                    .entry(k.into())
                    .or_default()
                    .push(json ! ({ "doc" : doc , "prev" : prev , "source" : word }));
            }
        }
        result
    }
    pub fn address_warnings(&self, rows: &[Value], jp: &BTreeMap<String, String>) -> BTreeMap<String, String> {
        let by_key: BTreeMap<_, _> = rows
            .iter()
            .map(|r| (key(r), r["translation"].as_str().unwrap_or("")))
            .collect();
        self.addresses(rows, jp)
            .into_iter()
            .flat_map(|(k, list)| list.into_iter().map(move |a| (k.clone(), a)))
            .filter_map(|(k, a)| {
                let prev = a["prev"].as_str()?;
                let doc = &self.docs[a["doc"].as_str()?];
                let form = |key: &str| {
                    let t = by_key[key];
                    let body = t.split_once('：').map_or(t, |p| p.1);
                    doc["forms"]
                        .as_array()?
                        .iter()
                        .filter_map(Value::as_str)
                        .filter(|v| body.contains(v))
                        .max_by_key(|s| s.len())
                };
                let (before, after) = (form(prev)?, form(&k)?);
                (before != after).then(|| {
                    (
                        k,
                        format!(
                            "{}：{prev} {before} → {after} · {}",
                            doc["title"].as_str().unwrap_or(""),
                            a["doc"].as_str().unwrap_or("")
                        ),
                    )
                })
            })
            .fold(BTreeMap::<String, String>::new(), |mut out, (k, w)| {
                out.entry(k)
                    .and_modify(|v| {
                        v.push('；');
                        v.push_str(&w);
                    })
                    .or_insert(w);
                out
            })
    }
}
