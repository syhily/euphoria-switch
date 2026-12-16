use super::*;

const SIGNALS: [&str; 5] = ["hot", "diverge", "marker", "rule", "same"];
struct Rule {
    cat: String,
    pattern: String,
    hint: String,
    matcher: Matcher,
}
enum Matcher {
    Literal,
    Regex(Regex),
    Suffix(String, Regex, bool),
}
impl Matcher {
    fn compile(pattern: &str) -> Result<Self> {
        if let Some(rest) = pattern.strip_prefix("(?<!") {
            let (exclude, word) = rest.split_once(')').context("invalid precondition")?;
            ensure!(
                exclude.chars().count() == 1,
                "expected single-character precondition"
            );
            return Ok(Self::Regex(Regex::new(&format!(
                "(?:^|[^{exclude}]){word}"
            ))?));
        }
        for (op, want) in [("(?=", true), ("(?!", false)] {
            if let Some((word, end)) = pattern.split_once(op) {
                let suffix = end.strip_suffix(')').context("invalid postcondition")?;
                return Ok(Self::Suffix(
                    word.into(),
                    Regex::new(&format!("^(?:{suffix})"))?,
                    want,
                ));
            }
        }
        Ok(Self::Regex(Regex::new(pattern)?))
    }
}
impl Rule {
    fn matches(&self, j: &str) -> bool {
        match &self.matcher {
            Matcher::Literal => j.contains(&self.pattern),
            Matcher::Regex(r) => r.is_match(j),
            Matcher::Suffix(word, r, want) => j
                .match_indices(word)
                .any(|(i, _)| r.is_match(&j[i + word.len()..]) == *want),
        }
    }
}
fn rule_rows(root: &Path) -> Result<Vec<(String, String, String, String)>> {
    let path = root.join("docs/translate/contracts/decisions.md");
    let raw = std::fs::read_to_string(&path)
        .with_context(|| format!("missing scan rules contract {}", path.display()))?;
    let lines: Vec<_> = raw.lines().collect();
    let start = lines
        .iter()
        .position(|line| line.trim() == "<!-- yu:table decisions.scan -->")
        .with_context(|| format!("{}: missing decisions.scan table", path.display()))?;
    let mut rows = vec![];
    for (offset, line) in lines.iter().enumerate().skip(start + 1) {
        let line = line.trim();
        if line == "<!-- yu:end -->" {
            break;
        }
        if line.is_empty() || !line.starts_with('|') {
            continue;
        }
        let fields: Vec<_> = line
            .trim_matches('|')
            .split('|')
            .map(|cell| cell.trim().trim_matches('`').trim())
            .collect();
        if fields.len() != 4 {
            bail!(
                "{}:{} scan rule needs 4 columns",
                path.display(),
                offset + 1
            );
        }
        if fields[0] == "类别" || fields.iter().all(|cell| cell.chars().all(|c| c == '-')) {
            continue;
        }
        let hint = if fields[3] == "—" {
            String::new()
        } else {
            fields[3].to_owned()
        };
        rows.push((
            fields[0].to_owned(),
            fields[1].to_owned(),
            fields[2].replace('｜', "|"),
            hint,
        ));
    }
    Ok(rows)
}

fn rules(root: &Path) -> Result<Vec<Rule>> {
    let mut rules = vec![];
    for (cat, kind, pattern, hint) in rule_rows(root)? {
        let mut hint = hint;
        let matcher = match kind.as_str() {
            "正则" => Matcher::compile(&pattern)?,
            "字面" | "拟声" => Matcher::Literal,
            _ => bail!("unknown rule kind {kind}"),
        };
        let mut variants = vec![];
        if kind == "拟声" {
            hint = "Onomatopoeia: translate by state/rhythm, not as a stiff verb".into();
            let kata: String = pattern
                .chars()
                .map(|c| {
                    if matches!(c, 'ぁ'..='ゖ') {
                        char::from_u32(c as u32 + 0x60).unwrap()
                    } else {
                        c
                    }
                })
                .collect();
            if kata != pattern {
                variants.push(Rule {
                    cat: cat.clone(),
                    pattern: kata,
                    hint: hint.clone(),
                    matcher: Matcher::Literal,
                });
            }
        }
        rules.push(Rule {
            cat,
            pattern,
            hint,
            matcher,
        });
        rules.extend(variants);
    }
    Ok(rules)
}
fn similarity(j: &str, m: &str, h: &str) -> Option<f64> {
    static MT: LazyLock<Regex> = LazyLock::new(|| Regex::new("^[^：:]{1,6}[:：]").unwrap());
    static HU: LazyLock<Regex> = LazyLock::new(|| Regex::new("^[^「]{1,6}「").unwrap());
    if h.is_empty()
        || h == j
        || j.chars().count() < 30
            && j.chars().all(|c| {
                matches!(c,'ぁ'..='ゖ'|'ァ'..='ヺ') || "ー「」『』…！？・。、　".contains(c)
            })
    {
        return None;
    }
    let m = MT.replace(m, "").replace(['“', '”'], "");
    let h = HU.replace(h, "").replace(['「', '」'], "");
    (m.chars().count() >= 6 && h.chars().count() >= 6).then(|| dice(&m, &h))
}
#[derive(Default)]
struct Counter(HashMap<String, (usize, usize)>);
impl Counter {
    fn add(&mut self, key: &str) {
        let i = self.0.len();
        self.0.entry(key.to_owned()).or_insert((0, i)).0 += 1;
    }
    fn ranked(&self) -> Vec<(&String, &(usize, usize))> {
        let mut entries = self.0.iter().collect::<Vec<_>>();
        entries.sort_by_key(|(_, (n, i))| (std::cmp::Reverse(*n), *i));
        entries
    }
}
#[derive(Default)]
struct Report {
    rows: Rows,
    jp: usize,
    hu: usize,
    signals: [usize; 5],
    scenes: BTreeMap<(String, u32), usize>,
    cats: Counter,
    patterns: Counter,
}
impl Report {
    fn collect(
        &mut self,
        docs: &crate::review::documents::Index,
        rules: &[Rule],
        origin: &str,
        sid: u32,
        v: Versions,
    ) {
        let addresses = docs.address_warnings(&v.text, &v.jp);
        for (r, j, m, h) in v.entries() {
            let hits: Vec<_> = docs
                .catalog
                .evaluate(key(r), j, m)
                .into_iter()
                .filter(|f| f.violation)
                .collect();
            let mechanical = docs.contract.check(key(r), m, j);
            let cases: Vec<_> = docs.recommended(j).collect();
            if !addresses.contains_key(key(r))
                && hits.is_empty()
                && mechanical.is_empty()
                && cases.is_empty()
                && (j.is_empty() || m.is_empty() || j == m)
            {
                continue;
            }
            self.jp += 1;
            self.hu += usize::from(!h.is_empty());
            let mut cats = vec![];
            let mut hints = Vec::<String>::new();
            if let Some(warning) = addresses.get(key(r)) {
                cats.push("address");
                hints.push(warning.clone());
            }
            if !cases.is_empty() {
                cats.push("decision");
                hints.extend(cases.into_iter().cloned());
            }
            if !mechanical.is_empty() {
                cats.push("contract");
                for (_, spec) in &mechanical {
                    hints.push(format!("{} · {}", spec.title, spec.doc));
                }
            }
            for f in &hits {
                let cat = if f.level.blocking() {
                    "term_required"
                } else {
                    "term_review"
                };
                if !cats.contains(&cat) {
                    cats.push(cat);
                }
                hints.push(format!("{} · {}", f.message(), f.doc));
            }
            for rule in rules.iter().filter(|rule| rule.matches(j)) {
                if !cats.contains(&rule.cat.as_str()) {
                    cats.push(rule.cat.as_str());
                }
                if !rule.hint.is_empty() && !hints.contains(&rule.hint) {
                    hints.push(rule.hint.clone());
                }
                self.patterns
                    .add(&format!("{}\t{}", rule.cat, rule.pattern));
            }
            let d = similarity(j, m, h);
            let signal = if mechanical.values().any(|s| s.block)
                || hits.iter().any(|f| f.level.blocking())
            {
                0
            } else if d.is_some_and(|n| n < 0.10) {
                1
            } else if cats.is_empty() {
                continue;
            } else if cats.iter().all(|&c| matches!(c, "tone" | "favor")) {
                3
            } else if d.is_some_and(|n| n >= 0.85) {
                4
            } else if d.is_some_and(|n| n < 0.30) {
                0
            } else {
                2
            };
            if cats.is_empty() {
                cats.push("diverge");
            }
            for cat in &cats {
                self.cats.add(cat);
            }
            self.signals[signal] += 1;
            *self.scenes.entry((origin.into(), sid)).or_default() += 1;
            let distance = d.map_or_else(
                || json!(""),
                |n| json!(format!("{n:.3}").parse::<f64>().unwrap()),
            );
            self.rows.push(json!({
                "key": key(r), "origin": origin, "signal": SIGNALS[signal], "cats": cats.join("+"),
                "d": distance, "hints": hints, "jp": j, "mt": m, "hu": h
            }));
        }
    }
    fn summary(&self) -> String {
        let [hot, diverge, marker, rule, same] = self.signals;
        let mut out = format!(
            "# special_scan summary\n\n- scanned {} lines (valid candidate sources), {} with human reference\n- candidate {} lines: hot={hot} (fixed-rule conflict or marker+human divergence 0.10~0.30), diverge={diverge} (human divergence<0.10), marker={marker} (marker only), rule={rule} (decisions.md criteria met, review), same={same} (current translation≈human)\n\n## By category\n\n",
            self.jp, self.hu, self.rows.len()
        );
        for (c, (n, _)) in self.cats.ranked() {
            writeln!(out, "- {c}: {n}").unwrap();
        }
        out.push_str("\n## By marker (top 30)\n\n```\n");
        for (pat, (n, _)) in self.patterns.ranked().into_iter().take(30) {
            writeln!(
                out,
                "  {pat}\t{n}{}",
                if *n > 200 {
                    " <- suggest rule-level handling"
                } else {
                    ""
                }
            )
            .unwrap();
        }
        out.push_str("```\n");
        out
    }
    fn output(mut self, dir: &Path, preview: bool) -> Result<()> {
        fn order(r: &Value) -> (Option<usize>, &str, &str) {
            (
                SIGNALS.iter().position(|s| r["signal"] == *s),
                val(r, "cats"),
                key(r),
            )
        }
        self.rows.sort_by(|a, b| order(a).cmp(&order(b)));
        let mut table = String::from("signal\tcats\tkey\tdice\thint\tjp\tmt\thu\n");
        for (i, r) in self.rows.iter().enumerate() {
            let d = if r["d"].is_number() {
                r["d"].to_string()
            } else {
                String::new()
            };
            let hint = r["hints"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" | ");
            let (signal, cats, k) = (val(r, "signal"), val(r, "cats"), key(r));
            let [j, m, h] = ["jp", "mt", "hu"].map(|s| val(r, s));
            writeln!(
                table,
                "{signal}\t{cats}\t{k}\t{d}\t{hint}\t{}\t{}\t{}",
                cut(j, 48),
                cut(m, 48),
                cut(h, 48)
            )?;
            if preview && i < 40 {
                println!(
                    "[{signal}] {cats} {k} d={d}\n  JP: {}\n  MT: {}",
                    cut(j, 60),
                    cut(m, 60)
                );
                if !h.is_empty() {
                    println!("  HU: {}", cut(h, 60));
                }
            }
        }
        let mut scenes = String::from("origin\tsid\tcandidates\n");
        for ((origin, sid), n) in &self.scenes {
            writeln!(scenes, "{origin}\t{sid}\t{n}")?;
        }
        let summary = self.summary();
        changes(vec![
            (dir.join("candidates.jsonl"), serialize(&self.rows)),
            (dir.join("candidates.tsv"), table.into_bytes()),
            (dir.join("by_scene.tsv"), scenes.into_bytes()),
            (dir.join("summary.md"), summary.clone().into_bytes()),
        ])?;
        println!(
            "{}\n-> {}/summary.md",
            summary
                .lines()
                .skip(2)
                .take(2)
                .collect::<Vec<_>>()
                .join("\n"),
            dir.display()
        );
        Ok(())
    }
}
pub(super) fn run(p: &Project, mut args: Vec<String>) -> Result<i32> {
    let out = option(&mut args, "--output")?
        .map(PathBuf::from)
        .unwrap_or_else(|| p.reports.join("special"));
    let rules = rules(&p.root)?;
    let catalog = p.documents()?;
    let mut report = Report::default();
    let all = args.is_empty();
    let ids = if all {
        p.ids()?
    } else {
        args.iter()
            .map(|s| s.parse::<u32>())
            .collect::<Result<Vec<_>, _>>()?
    };
    for sid in ids {
        report.collect(
            &catalog,
            &rules,
            "scene",
            sid,
            Versions::load(|s| p.scene(sid, s))?,
        );
    }
    if all {
        for group in ["choices", "literals"] {
            report.collect(
                &catalog,
                &rules,
                group,
                0,
                Versions::load(|s| p.group(group, s))?,
            );
        }
    }
    report.output(&out, !all)?;
    Ok(0)
}
