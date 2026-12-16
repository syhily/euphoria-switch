use super::*;
use validate::Issue;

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
            writeln!(
                report,
                "{}\t{k}\t{msg}\t{}\t{text}",
                f.level.name(),
                get(jp, k)
            )
            .unwrap();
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

pub(super) fn run(p: &Project, mut args: Vec<String>) -> Result<i32> {
    let strict = flag(&mut args, "--strict");
    let out = option(&mut args, "--output")?
        .map(PathBuf::from)
        .unwrap_or_else(|| p.reports.join("qa"));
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
    for (prefix, list) in [
        ("", &issues),
        ("pipeline_", &pipeline.issues),
        ("group_", &other),
    ] {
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
    let [hard, high, medium] =
        ["hard", "high", "medium"].map(|s| counts.get(s).copied().unwrap_or_default());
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
    summary.push_str(&small);
    for (name, data) in [
        ("all_issues.tsv", issues.iter().map(Issue::line).collect()),
        ("terms.tsv", terms),
        ("examples.tsv", examples),
        ("address.tsv", addresses),
        (
            "pipeline.tsv",
            pipeline.issues.iter().map(Issue::line).collect(),
        ),
        ("duplicate.tsv", duplicates),
        ("decision_dup.tsv", warnings.concat()),
        ("summary.md", summary.clone()),
    ] {
        files.push((out.join(name), data.into_bytes()));
    }
    changes(files)?;
    println!("{summary}-> {}/summary.md", out.display());
    Ok(i32::from(
        strict && (!counts.is_empty() || !warnings.is_empty()),
    ))
}

fn reports(docs: &crate::review::documents::Index, c: &Corpus) -> (String, String) {
    let current = c
        .text
        .iter()
        .enumerate()
        .map(|(i, r)| (key(r), (i, val(r, "translation"))))
        .collect();
    let render = |m: BTreeMap<String, String>| {
        m.into_iter()
            .map(|(k, v)| format!("{k}\t{v}\n"))
            .collect::<String>()
    };
    (
        render(docs.examples_check(&current).1),
        render(docs.address_warnings(&c.text, &c.jp)),
    )
}
pub(super) fn rules(p: &Project, mut args: Vec<String>) -> Result<i32> {
    if args
        .iter()
        .any(|s| matches!(s.as_str(), "--strict" | "--staged" | "--diff"))
    {
        return gate::run(p, args);
    }
    let docs = p.documents()?;
    let catalog = &docs.catalog;
    if let Some(k) = option(&mut args, "--explain")? {
        ensure!(args.is_empty(), "rules --explain KEY");
        let mut c = p.all()?;
        for group in ["choices", "literals"] {
            c.text.extend(read(&p.group(group, ""))?);
            c.jp.extend(field(read(&p.group(group, ".jp"))?, "text"));
        }
        let terms = catalog.terms();
        let row = |key_id: &str| {
            c.text
                .iter()
                .find(|r| key(r) == key_id)
                .with_context(|| format!("entry not found: {key_id}"))
        };
        let text = val(row(&k)?, "translation");
        let jp = get(&c.jp, &k);
        println!("{k}\nJapanese: {jp}\nTranslation: {text}");
        for f in catalog.evaluate(&k, jp, text) {
            for t in terms.iter().filter(|t| {
                t["source"] == f.source && t["doc"] != f.doc && f.level != crate::terms::Level::Hard
            }) {
                println!(
                    "Default: {} → {} · {}",
                    f.source,
                    val(t, "expected"),
                    val(t, "doc")
                );
            }
            println!("{} · {} · {} · {}", f.verdict, f.message(), f.reason, f.doc);
        }
        for (target, origins) in &catalog.landings {
            if origins.iter().any(|(src, _)| src == &k) {
                let landing = row(target)?;
                ensure!(
                    landing["line"].is_u64() && landing["line"] == row(&k)?["line"],
                    "cross-entry targets are not on the same line"
                );
                let t = val(landing, "translation");
                println!("on-screen target: {target} · {t}");
                catalog.enforce(target, get(&c.jp, target), t)?;
            }
        }
        for (id, spec) in docs.contract.check(&k, text, jp) {
            println!("{id} · {} · {} · {}", spec.title, spec.action, spec.doc);
        }
        for id in docs.recommended(jp) {
            println!("decision: {id}");
        }
        return Ok(0);
    }
    let query = option(&mut args, "--related")?;
    let check = flag(&mut args, "--check");
    ensure!(
        args.is_empty() && !(check && query.is_some()),
        "rules [--check | --related JAPANESE]"
    );
    let corpus = p.all()?;
    if let Some(q) = query {
        ensure!(!q.trim().is_empty(), "Japanese text cannot be empty");
        let groups = catalog.query_groups(&q);
        let mut count = 0;
        for row in &corpus.text {
            let k = key(row);
            let jp = get(&corpus.jp, k);
            let cn = val(row, "translation");
            let related = if groups.is_empty() {
                jp.contains(&q)
            } else {
                !catalog.groups(jp).is_disjoint(&groups)
            };
            if !related {
                continue;
            }
            let hints = catalog
                .evaluate(k, jp, cn)
                .into_iter()
                .filter(|f| {
                    f.violation
                        || q.contains(f.source)
                        || !catalog.groups(f.source).is_disjoint(&groups)
                })
                .map(|f| format!("{} {}", f.message(), f.doc))
                .collect::<Vec<_>>();
            println!("{k}\t{jp}\t{cn}\t{}", hints.join("；"));
            count += 1;
        }
        println!("related translations: {count}");
    } else {
        docs.check_samples(&corpus.text)?;
        println!("{}", docs.scene_summary());
        catalog.audit(&corpus.jp)?;
        let mut choices = read(&p.group("choices", ""))?;
        let literals = read(&p.group("literals", ""))?;
        let mismatches = docs.contract.bindings.mismatches(&choices, &literals);
        ensure!(
            mismatches.is_empty(),
            "option and match-point translations mismatch: {mismatches:?}"
        );
        choices.extend(literals);
        choices.extend(read(&p.group("characters", ""))?);
        docs.audit(&corpus.text, &corpus.jp, &choices)?;
        let (examples, addresses) = reports(&docs, &corpus);
        print!("{examples}{addresses}");
    }
    Ok(0)
}
