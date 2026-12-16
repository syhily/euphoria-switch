use super::*;

pub(super) struct Issue {
    pub severity: &'static str,
    pub key: String,
    pub rule: &'static str,
    pub detail: String,
}
impl Issue {
    pub fn new(
        severity: &'static str,
        k: &str,
        rule: &'static str,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            severity,
            key: k.into(),
            rule,
            detail: detail.into(),
        }
    }
    pub fn line(&self) -> String {
        format!(
            "{}\t{}\t{}\t{}\n",
            self.severity, self.key, self.rule, self.detail
        )
    }
}
pub(super) struct Report {
    pub issues: Vec<Issue>,
    pub checked: usize,
    pub counts: Value,
    profile: Value,
}
fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}
fn first<'a>(v: &'a Value, fields: &[&str]) -> &'a str {
    fields
        .iter()
        .map(|k| val(v, k))
        .find(|s| !s.is_empty())
        .unwrap_or("")
}
pub(super) fn profile(meta: &Value, args: &mut Vec<String>) -> Result<Value> {
    let mut profile = if meta["meta"]["text_pipeline"].is_object() {
        meta["meta"]["text_pipeline"].clone()
    } else {
        meta["text_pipeline"].clone()
    };
    if !profile.is_object() {
        profile = json!({});
    }
    let fallback = meta["meta"]["character_marks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r["mark"].as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    for (flag, name) in [("--mark", "marks"), ("--source-mark", "source_marks")] {
        let mut marks = vec![];
        while let Some(mark) = option(args, flag)? {
            if !mark.is_empty() {
                marks.push(mark);
            }
        }
        if marks.is_empty() {
            marks = strings(&profile[name]);
        }
        if marks.is_empty() {
            marks = fallback.clone();
        }
        if marks.is_empty() && name == "source_marks" {
            marks = strings(&profile["marks"]);
        }
        profile[name] = json!(marks);
    }
    if !profile["ruby"].is_object() {
        profile["ruby"] = json!({});
    }
    for field in ["open", "mid", "close"] {
        if let Some(s) = option(args, &format!("--ruby-{field}"))? {
            profile["ruby"][field] = json!(s);
        }
    }
    let mut sep = first(&profile, &["two_part_separator", "two_part"]);
    if sep.is_empty() {
        sep = val(&profile["two_part"], "separator");
    }
    profile["two_part_separator"] =
        json!(option(args, "--two-part-separator")?.unwrap_or_else(|| sep.to_owned()));
    ensure!(args.is_empty(), "unknown argument {args:?}");
    Ok(profile)
}
fn spans<'a>(mut text: &'a str, open: &str, close: &str) -> Vec<&'a str> {
    let mut parts = vec![];
    while let Some((_, tail)) = text.split_once(open) {
        let Some((part, rest)) = tail.split_once(close) else {
            break;
        };
        parts.push(part);
        text = rest;
    }
    parts
}
pub(super) fn validate(p: &Project, corpus: &Corpus, mut args: Vec<String>) -> Result<Report> {
    let meta: Value = serde_json::from_slice(&fs::read(p.input.join("metadata.json"))?)?;
    ensure!(
        matches!(
            meta["schema"].as_str(),
            Some(crate::SCHEMA_V1 | crate::SCHEMA_V2)
        ),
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
                if src.starts_with(l)
                    && src.ends_with(h)
                    && !(target.starts_with(l) && target.ends_with(h))
                {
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
                        if !name.is_empty()
                            && val(r, "name") == src.rsplit_once(sep).unwrap().0
                            && name != l
                        {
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
    let literal: HashMap<_, _> = literals
        .iter()
        .map(|r| (key(r), val(r, "translation")))
        .collect();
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
            if let Some(&(src, target, ref prefix)) =
                matches.iter().find(|(_, _, prefix)| jp.starts_with(prefix))
            {
                checked += 1;
                let marked = |name: &str, ms: &[String]| {
                    cn.strip_prefix(name)
                        .is_some_and(|rest| ms.iter().any(|m| rest.starts_with(m)))
                };
                if !marked(target, &marks) {
                    let (severity, rule) = if cn.trim().is_empty() {
                        (
                            if src == target { "medium" } else { "hard" },
                            "speaker_prefix",
                        )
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
            format!(
                "options and match points must match exactly: {}",
                group.join("、")
            ),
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
pub(super) fn run(p: &Project, mut args: Vec<String>) -> Result<i32> {
    let strict = flag(&mut args, "--strict");
    let corpus = p.all()?;
    let report = validate(p, &corpus, args)?;
    let hard = report
        .issues
        .iter()
        .filter(|i| i.severity == "hard")
        .count();
    let medium = report.issues.len() - hard;
    println!(
        "profile schema='{}' marks={} ruby_policy='{}'",
        val(&report.profile, "name_api"),
        report.profile["marks"],
        val(&report.profile, "ruby_policy")
    );
    println!(
        "speaker lines checked={} hard={hard} medium={medium}",
        report.checked
    );
    for issue in report.issues.iter().take(30) {
        print!("{}", issue.line());
    }
    if report.issues.len() > 30 {
        println!("... {} more", report.issues.len() - 30);
    }
    let mut failed = hard > 0 || strict && medium > 0;
    if let Err(e) = split::check(p) {
        eprintln!("scene integrity: {e:#}");
        failed = true;
    }
    Ok(i32::from(failed))
}
