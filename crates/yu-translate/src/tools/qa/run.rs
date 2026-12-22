use std::collections::BTreeMap;
use std::collections::HashMap;
use std::fmt::Write;
use std::path::PathBuf;

use anyhow::Result;
use anyhow::ensure;

use crate::review::field;
use crate::review::key;
use crate::tools::Project;
use crate::tools::flag;
use crate::tools::merge;
use crate::tools::option;
use crate::tools::qa::check;
use crate::tools::qa::duplicates;
use crate::tools::qa::reports;
use crate::tools::qa::warnings;
use crate::tools::read;
use crate::tools::val;
use crate::tools::validate;
use crate::tools::validate::Issue;

pub fn run(p: &Project, mut args: Vec<String>) -> Result<i32> {
    let strict = flag(&mut args, "--strict");
    let out = option(&mut args, "--output")?.map_or_else(|| p.reports.join("qa"), PathBuf::from);
    ensure!(args.is_empty(), "qa [--strict] [--output DIR]");
    let c = p.all()?;
    let pipeline = validate::validate(p, &c, vec![])?;
    let docs = p.documents()?;
    docs.check_samples(&c.text)?;
    let mut terms = String::from("级别\tkey\t依据\t日文\t译文\n");
    let mut issues = check(&docs, &mut terms, &c.text, &c.jp);
    for link in docs.mismatches(&c.text) {
        issues.push(Issue::new(
            "hard",
            &link.keys[0],
            "replay",
            format!("{} · {} · {}", link.title, link.keys.join("、"), link.doc),
        ));
    }
    let (dup, duplicates) = duplicates(&c);
    let mut decisions = vec![];
    for sid in merge::decision_ids(p)? {
        decisions.extend(read(&p.decisions(sid))?);
    }
    let warnings = warnings(&c, &decisions);
    let mut small = String::new();
    let mut other = vec![];
    for name in crate::GROUPS {
        let rows = read(&p.group(name, ""))?;
        let jp = field(read(&p.group(name, ".jp"))?, "text");
        let mut found = if name == "characters" {
            Vec::new()
        } else {
            check(&docs, &mut terms, &rows, &jp)
        };
        if name == "characters" {
            for row in &rows {
                for col in ["match_translation", "name_translation"] {
                    let t = val(row, col);
                    if crate::review::issues(t, "").contains("kana") {
                        found.push(Issue::new("hard", key(row), "kana", format!("{col}: {t}")));
                    }
                }
            }
        }
        for i in &found {
            print!("{name} {}", i.line());
        }
        writeln!(small, "- {name}: {} issues", found.len())?;
        other.extend(found);
    }
    let mut rules: BTreeMap<String, String> = BTreeMap::new();
    let mut counts = HashMap::new();
    for (prefix, list) in [("", &issues), ("pipeline_", &pipeline.issues), ("group_", &other)] {
        for i in list {
            *counts.entry(i.severity).or_insert(0usize) += 1;
            writeln!(
                rules.entry(format!("{prefix}{}", i.rule)).or_default(),
                "{}\t{}\t{}",
                i.severity,
                i.key,
                i.detail
            )?;
        }
    }
    let [hard, high, medium] = ["hard", "high", "medium"].map(|s| counts.get(s).copied().unwrap_or_default());
    let mut summary = format!(
        "# QA summary\n\n\
         - issues: {} (hard={hard}, high={high}, medium={medium})\n\
         - text_pipeline: checked={} issues={}\n\
         - dup_groups: {dup}\n- decision_dup: {}\n- scenes: {} (text={})\n",
        hard + high + medium,
        pipeline.checked,
        pipeline.issues.len(),
        warnings.len(),
        pipeline.counts["scenes"],
        pipeline.counts["text"]
    );
    let mut files = vec![];
    for (name, data) in rules {
        writeln!(summary, "  - {name}: {}", data.lines().count())?;
        files.push((out.join(format!("{name}.tsv")), data.into_bytes()));
    }
    writeln!(
        summary,
        "- Manual terminology review: {} hints (terms.tsv)",
        terms.lines().filter(|s| s.starts_with("review\t")).count()
    )?;
    let (examples, addresses) = reports(&docs, &c);
    writeln!(
        summary,
        "- Example review {}, address parallel {}",
        examples.lines().count(),
        addresses.lines().count()
    )?;
    let (unused_variants, term_variants) = crate::tools::qa::unused_term_variants(&docs, &c);
    writeln!(
        summary,
        "- Term variants unused in body: {unused_variants} (term_variants.tsv, non-blocking)"
    )?;
    summary.push_str(&small);
    for (name, data) in [
        ("all_issues.tsv", issues.iter().map(Issue::line).collect()),
        ("terms.tsv", terms),
        ("examples.tsv", examples),
        ("address.tsv", addresses),
        ("pipeline.tsv", pipeline.issues.iter().map(Issue::line).collect()),
        ("duplicate.tsv", duplicates),
        ("decision_dup.tsv", warnings.concat()),
        ("term_variants.tsv", term_variants),
        ("summary.md", summary.clone()),
    ] {
        files.push((out.join(name), data.into_bytes()));
    }
    let keep: std::collections::BTreeSet<PathBuf> = files.iter().map(|(p, _)| p.clone()).collect();
    let mut batch: Vec<(PathBuf, Option<Vec<u8>>)> = files.into_iter().map(|(p, b)| (p, Some(b))).collect();
    if out.is_dir() {
        for entry in std::fs::read_dir(&out)? {
            let path = entry?.path();
            if path.extension().is_some_and(|ext| ext == "tsv") && !keep.contains(&path) {
                batch.push((path, None));
            }
        }
    }
    crate::tools::replace(batch)?;
    println!("{summary}-> {}/summary.md", out.display());
    Ok(i32::from(strict && (!counts.is_empty() || !warnings.is_empty())))
}
