use std::collections::BTreeMap;
use std::collections::HashMap;
use std::fs;

use anyhow::Context;
use anyhow::Result;
use anyhow::ensure;
use serde_json::Value;
use serde_json::json;

use crate::review::key;
use crate::tools::Corpus;
use crate::tools::Project;
use crate::tools::get;
use crate::tools::read;
use crate::tools::val;
use crate::tools::validate::Issue;
use crate::tools::validate::Report;
use crate::tools::validate::first;
use crate::tools::validate::profile;
use crate::tools::validate::spans;
use crate::tools::validate::strings;
pub fn validate(p: &Project, corpus: &Corpus, mut args: Vec<String>) -> Result<Report> {
    let meta: Value = serde_json::from_slice(&fs::read(p.input.join("metadata.json"))?)?;
    ensure!(
        matches!(meta["schema"].as_str(), Some(crate::SCHEMA_V1 | crate::SCHEMA_V2)),
        "unsupported schema {}",
        meta["schema"]
    );
    let profile = profile(&meta, &mut args)?;
    let marks = strings(&profile["marks"]);
    let mut source_marks = strings(&profile["source_marks"]);
    source_marks.sort_by_key(|s| std::cmp::Reverse(s.chars().count()));
    let sep = val(&profile, "two_part_separator");
    let mut issues = vec![];
    if marks.is_empty() || source_marks.is_empty() {
        issues.push(Issue::new(
            "medium",
            "text_pipeline",
            "marks",
            "missing name-tag recognition mark; skipping prefix check",
        ));
    }
    let jp_names = read(&p.group("characters", ".jp"))?;
    let by_key: HashMap<_, _> = jp_names.iter().map(|r| (key(r), r)).collect();
    let names = read(&p.group("characters", ""))?;
    let mut matches = vec![];
    for r in &names {
        let k = key(r);
        let mut src = first(r, &["match", "display"]);
        let target = first(r, &["match_translation", "display_translation"]);
        let name = val(r, "name_translation");
        if !target.is_empty() {
            for (l, h) in [
                ('【', '】'),
                ('「', '」'),
                ('『', '』'),
                ('（', '）'),
                ('(', ')'),
                ('“', '”'),
            ] {
                if src.starts_with(l) && src.ends_with(h) && !(target.starts_with(l) && target.ends_with(h)) {
                    issues.push(Issue::new(
                        "hard",
                        k,
                        "bracket_pair",
                        format!("{src} did not preserve brackets {l}{h}"),
                    ));
                }
            }
            if !sep.is_empty() && src.contains(sep) {
                match target.rsplit_once(sep) {
                    Some((l, right)) if !l.trim().is_empty() && !right.trim().is_empty() => {
                        if !name.is_empty() && val(r, "name") == src.rsplit_once(sep).unwrap().0 && name != l {
                            issues.push(Issue::new(
                                "hard",
                                k,
                                "two_part_name_mismatch",
                                format!("name plate {name} does not match left segment {l}"),
                            ));
                        }
                    }
                    _ => issues.push(Issue::new(
                        "hard",
                        k,
                        "two_part_separator",
                        format!("{target} missing two-part name tag or separator {sep}"),
                    )),
                }
            }
        }
        if !val(r, "name").is_empty() && name.is_empty() {
            issues.push(Issue::new(
                "medium",
                k,
                "empty_name_translation",
                "name plate display string is untranslated; keeping source text",
            ));
        }
        if src.is_empty() {
            if let Some(jp) = by_key.get(k) {
                src = first(jp, &["match", "display"]);
            }
        }
        if !src.is_empty() {
            for mark in &source_marks {
                matches.push((
                    src,
                    if target.is_empty() { src } else { target },
                    format!("{src}{mark}"),
                ));
            }
        }
    }
    matches.sort_by_key(|(src, _, _)| std::cmp::Reverse(src.chars().count()));
    let literals = read(&p.group("literals", ""))?;
    let literal: HashMap<_, _> = literals.iter().map(|r| (key(r), val(r, "translation"))).collect();
    for (k, src) in profile["mark_sites"].as_object().into_iter().flatten() {
        let src = src.as_str().context("invalid mark_sites")?;
        let expected = profile["mark_map"][src].as_str().unwrap_or(src);
        match literal.get(k.as_str()) {
            None => issues.push(Issue::new(
                "hard",
                k,
                "mark_registration",
                "registration point is missing corresponding literal entry",
            )),
            Some(&t) if !t.is_empty() && t != expected => issues.push(Issue::new(
                "hard",
                k,
                "mark_registration",
                format!("recognition mark should be {expected}, got {t}"),
            )),
            _ => {}
        }
    }
    let ruby = &profile["ruby"];
    let (open, mid, close) = (val(ruby, "open"), val(ruby, "mid"), val(ruby, "close"));
    let mut checked = 0;
    for r in &corpus.text {
        if r["source"] != "word" {
            continue;
        }
        let k = key(r);
        let jp = get(&corpus.jp, k);
        let cn = val(r, "translation");
        if !marks.is_empty() {
            if let Some(&(src, target, ref prefix)) = matches.iter().find(|(_, _, prefix)| jp.starts_with(prefix)) {
                checked += 1;
                let marked = |name: &str, ms: &[String]| {
                    cn.strip_prefix(name)
                        .is_some_and(|rest| ms.iter().any(|m| rest.starts_with(m)))
                };
                if !marked(target, &marks) {
                    let (severity, rule) = if cn.trim().is_empty() {
                        (if src == target { "medium" } else { "hard" }, "speaker_prefix")
                    } else if marked(src, &source_marks) {
                        ("hard", "speaker_prefix")
                    } else if marked(target, &source_marks) {
                        ("hard", "recognition_mark")
                    } else if cn.starts_with(target) {
                        ("hard", "speaker_prefix")
                    } else {
                        ("hard", "speaker_prefix_omitted")
                    };
                    issues.push(Issue::new(
                        severity,
                        k,
                        rule,
                        format!("prefix {prefix} should translate to {target} + {marks:?}"),
                    ));
                }
            }
        }
        if !open.is_empty() && !close.is_empty() {
            match profile["ruby_policy"].as_str().unwrap_or("preserve") {
                "drop" if cn.contains(open) || cn.contains(close) => issues.push(Issue::new(
                    "hard",
                    k,
                    "ruby_policy",
                    "ruby_policy=drop, but translation still contains ruby mark",
                )),
                "preserve" => {
                    let a = spans(jp, open, close);
                    let b = spans(cn, open, close);
                    if a.len() != b.len() {
                        issues.push(Issue::new(
                            "hard",
                            k,
                            "ruby_count",
                            format!("ruby count {} -> {}", a.len(), b.len()),
                        ));
                    } else if !mid.is_empty() {
                        for (i, (x, y)) in a.iter().zip(b).enumerate() {
                            if x.contains(mid) && !y.contains(mid) {
                                issues.push(Issue::new(
                                    "hard",
                                    k,
                                    "ruby_separator",
                                    format!("ruby {} missing separator", i + 1),
                                ));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let mut counts = BTreeMap::from([
        ("characters", names.len()),
        ("literals", literals.len()),
        ("text", corpus.text.len()),
        ("scenes", corpus.ids.len()),
    ]);
    let choices = read(&p.group("choices", ""))?;
    counts.insert("choices", choices.len());
    for group in crate::bindings::Bindings::load(&p.input)?.mismatches(&choices, &literals) {
        issues.push(Issue::new(
            "hard",
            &group[0],
            "choice_mismatch",
            format!("options and match points must match exactly: {}", group.join("、")),
        ));
    }
    for (name, count) in &counts {
        if let Some(expected) = meta["meta"]["counts"][*name].as_u64() {
            if expected != *count as u64 {
                issues.push(Issue::new(
                    "hard",
                    name,
                    "metadata_count",
                    format!("actual {count} != metadata {expected}"),
                ));
            }
        }
    }
    Ok(Report {
        issues,
        checked,
        counts: json!(counts),
        profile,
    })
}
