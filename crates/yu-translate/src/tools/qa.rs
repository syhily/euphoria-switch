mod rules;
mod run;
mod variants;

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::fmt::Write;

pub(super) use rules::rules;
pub use run::run;
use serde_json::Value;
pub(super) use variants::unused_term_variants;

use crate::review::key;
use crate::tools::Corpus;
use crate::tools::cut;
use crate::tools::get;
use crate::tools::val;
use crate::tools::validate::Issue;

fn check(
    docs: &crate::review::documents::Index,
    report: &mut String,
    rows: &[Value],
    jp: &BTreeMap<String, String>,
) -> Vec<Issue> {
    let mut issues = Vec::new();
    for row in rows {
        let k = key(row);
        let text = val(row, "translation");
        for f in docs.catalog.evaluate(k, get(jp, k), text) {
            if !f.violation {
                continue;
            }
            let msg = format!("{} · {} · {}", f.message(), f.reason, f.doc);
            writeln!(report, "{}\t{k}\t{msg}\t{}\t{text}", f.level.name(), get(jp, k)).unwrap();
            if f.level.blocking() {
                issues.push(Issue::new(
                    "hard",
                    k,
                    if f.level == crate::terms::Level::Hard {
                        "jp_term"
                    } else {
                        "term_required"
                    },
                    msg,
                ));
            }
        }
        for (rule, spec) in docs.contract.check(k, text, get(jp, k)) {
            if spec.block {
                issues.push(Issue::new(
                    "hard",
                    k,
                    rule,
                    format!("{} · {} · {}", spec.title, spec.action, cut(text, 50)),
                ));
            } else {
                writeln!(
                    report,
                    "review\t{k}\t{} · {} · {}\t{}\t{text}",
                    spec.title,
                    spec.action,
                    spec.doc,
                    get(jp, k)
                )
                .unwrap();
            }
        }
    }
    issues.sort_by(|a, b| (a.severity, &a.key).cmp(&(b.severity, &b.key)));
    issues
}
fn duplicates(c: &Corpus) -> (usize, String) {
    let mut order = vec![];
    let mut variants: HashMap<&str, BTreeMap<&str, Vec<&str>>> = HashMap::new();
    for r in &c.text {
        let k = key(r);
        let j = get(&c.jp, k);
        if j.is_empty() {
            continue;
        }
        variants
            .entry(j)
            .or_insert_with(|| {
                order.push(j);
                BTreeMap::new()
            })
            .entry(val(r, "translation"))
            .or_default()
            .push(k);
    }
    let mut count = 0;
    let mut out = String::new();
    for j in order {
        let group = &variants[j];
        if group.len() > 1 {
            count += 1;
            for (text, keys) in group {
                writeln!(
                    out,
                    "{}\t{}\t{}",
                    cut(j, 60),
                    cut(text, 60),
                    keys[..keys.len().min(6)].join(",")
                )
                .unwrap();
            }
        }
    }
    (count, out)
}
pub(super) fn warnings(c: &Corpus, decisions: &[Value]) -> Vec<String> {
    let mut by_jp: HashMap<&str, Vec<&Value>> = HashMap::new();
    let mut known = HashMap::new();
    for r in &c.text {
        let j = get(&c.jp, key(r));
        if !j.is_empty() {
            by_jp.entry(j).or_default().push(r);
        }
        known.insert(key(r), val(r, "translation"));
    }
    let mut out = vec![];
    for d in decisions {
        let k = key(d);
        let text = val(d, "text");
        if known.get(k) != Some(&text) {
            continue;
        }
        let j = get(&c.jp, k);
        for row in by_jp.get(j).into_iter().flatten() {
            let t = val(row, "translation");
            if t != text {
                out.push(format!(
                    "{}\t{k}\t{}\t{}\t{}\n",
                    cut(j, 40),
                    cut(text, 40),
                    key(row),
                    cut(t, 40)
                ));
            }
        }
    }
    out
}

fn reports(docs: &crate::review::documents::Index, c: &Corpus) -> (String, String) {
    let current = c
        .text
        .iter()
        .enumerate()
        .map(|(i, r)| (key(r), (i, val(r, "translation"))))
        .collect();
    let render = |m: BTreeMap<String, String>| m.into_iter().map(|(k, v)| format!("{k}\t{v}\n")).collect::<String>();
    (
        render(docs.examples_check(&current).1),
        render(docs.address_warnings(&c.text, &c.jp)),
    )
}
