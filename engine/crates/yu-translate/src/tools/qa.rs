use super::*;
use validate::Issue;

fn check(rows: &[Value], jp: &BTreeMap<String, String>) -> Vec<Issue> {
    let mut issues = Vec::new();
    for row in rows {
        let k = key(row);
        let text = val(row, "translation");
        for (rule, severity) in crate::review::issues(text, get(jp, k)) {
            issues.push(Issue::new(severity, k, rule, cut(text, 50)));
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

pub(super) fn run(p: &Project, mut args: Vec<String>) -> Result<i32> {
    let strict = flag(&mut args, "--strict");
    let out = option(&mut args, "--output")?
        .map(PathBuf::from)
        .unwrap_or_else(|| p.reports.join("qa"));
    ensure!(args.is_empty(), "qa [--strict] [--output DIR]");
    let c = p.all()?;
    let pipeline = validate::validate(p, &c, vec![])?;
    let issues = check(&c.text, &c.jp);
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
            check(&rows, &jp)
        };
        if name == "characters" {
            for row in &rows {
                for col in ["match_translation", "name_translation"] {
                    let t = val(row, col);
                    if crate::review::issues(t, "").contains_key("kana") {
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
    summary.push_str(&small);
    for (name, data) in [
        ("all_issues.tsv", issues.iter().map(Issue::line).collect()),
        ("pipeline.tsv", pipeline.issues.iter().map(Issue::line).collect()),
        ("duplicate.tsv", duplicates),
        ("decision_dup.tsv", warnings.concat()),
        ("summary.md", summary.clone()),
    ] {
        files.push((out.join(name), data.into_bytes()));
    }
    changes(files)?;
    println!("{summary}-> {}/summary.md", out.display());
    Ok(i32::from(strict && (!counts.is_empty() || !warnings.is_empty())))
}
