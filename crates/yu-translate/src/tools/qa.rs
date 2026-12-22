mod run;
pub use run::run;

mod rules;

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::fmt::Write;

pub(super) use rules::rules;
use serde_json::Value;

use super::validate::Issue;
use crate::review::key;
use crate::tools::Corpus;
use crate::tools::cut;
use crate::tools::get;
use crate::tools::val;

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

pub(super) fn unused_term_variants(docs: &crate::review::documents::Index, c: &Corpus) -> (usize, String) {
    let Some(raw) = docs.sources.get("docs/translate/contracts/glossary.md") else {
        return (0, String::new());
    };
    let mut in_table = false;
    let mut out = String::from("日文词形\t级别\t零命中变体\t样本句数\t文档\t示例 key\n");
    let mut count = 0usize;
    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if !trimmed.starts_with('|') || !trimmed.ends_with('|') {
            in_table = false;
            continue;
        }
        let cells: Vec<&str> = trimmed[1..trimmed.len() - 1].split('|').map(str::trim).collect();
        if cells.len() != 4 {
            continue;
        }
        if cells == ["日文", "译法", "级别", "说明"] {
            in_table = true;
            continue;
        }
        if !in_table || cells[0].trim_matches(['-', ':', ' ']).is_empty() {
            continue;
        }
        let (jp_term, trans, level) = (cells[0], cells[1], cells[2]);
        if !matches!(level, "固定" | "复核") {
            continue;
        }
        if jp_term.chars().count() < 2 || jp_term.contains(['^', '(', '（', '[', '…', '、', '／']) {
            continue;
        }
        if trans.contains('→') || matches!(trans, "-" | "—") {
            continue;
        }
        let variants: Vec<String> = trans
            .split('／')
            .map(|v| strip_parens(v).trim().to_owned())
            .filter(|v| !v.is_empty())
            .collect();
        if variants.is_empty() {
            continue;
        }
        let mut sample_count = 0usize;
        let mut hits = vec![0usize; variants.len()];
        let mut first_key = String::new();
        for row in &c.text {
            let k = key(row);
            let j = get(&c.jp, k);
            if !j.contains(jp_term) {
                continue;
            }
            if !docs.catalog.matches(j).any(|matched| matched == jp_term) {
                continue;
            }
            let cn = val(row, "translation");
            if first_key.is_empty() {
                k.clone_into(&mut first_key);
            }
            sample_count += 1;
            for (i, variant) in variants.iter().enumerate() {
                if variant_in_text(variant, cn) {
                    hits[i] += 1;
                }
            }
        }
        if sample_count == 0 {
            continue;
        }
        for (i, variant) in variants.iter().enumerate() {
            if hits[i] == 0 {
                count += 1;
                writeln!(
                    out,
                    "{jp_term}\t{level}\t{variant}\t{sample_count}\tglossary.md:L{}\t{first_key}",
                    idx + 1
                )
                .unwrap();
            }
        }
    }
    (count, out)
}

fn strip_parens(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    for ch in s.chars() {
        if matches!(ch, '（' | '(') {
            depth += 1;
        } else if matches!(ch, '）' | ')') {
            depth = depth.saturating_sub(1);
        } else if depth == 0 {
            out.push(ch);
        }
    }
    out
}

fn variant_in_text(variant: &str, cn: &str) -> bool {
    let parts: Vec<&str> = variant.split('…').map(str::trim).filter(|p| !p.is_empty()).collect();
    match parts.len() {
        0 => false,
        1 => cn.contains(parts[0]),
        _ => {
            let chars: Vec<char> = cn.chars().collect();
            let mut cursor = 0usize;
            let mut prev_end = 0usize;
            for (i, part) in parts.iter().enumerate() {
                let p_chars: Vec<char> = part.chars().collect();
                let limit = chars.len().saturating_sub(p_chars.len());
                let mut found = None;
                if cursor <= limit {
                    for start in cursor..=limit {
                        if chars[start..start + p_chars.len()] == p_chars[..] {
                            found = Some(start);
                            break;
                        }
                    }
                }
                let Some(start) = found else { return false };
                if i > 0 && start > prev_end && start - prev_end > 16 {
                    return false;
                }
                prev_end = start + p_chars.len();
                cursor = prev_end;
            }
            true
        }
    }
}
