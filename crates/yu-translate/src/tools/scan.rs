mod report;
pub use report::Report;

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
pub fn run(p: &Project, mut args: Vec<String>) -> Result<i32> {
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
