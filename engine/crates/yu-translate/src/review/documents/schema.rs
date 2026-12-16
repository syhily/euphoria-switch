use super::*;
use pulldown_cmark::{Event, Options, Parser, Tag};

const TABLES: &[(&str, &str, &str)] = &[
    (
        "glossary",
        "people address mechanics actions story context adult ui",
        "日文|译法|级别|说明",
    ),
    ("terminology", "bans", "译文用词|译法|级别|说明"),
    ("terminology", "conditional", "范围|译文用词|译法|说明"),
    ("terminology", "overrides", "范围|日文|译法|理由"),
    (
        "terminology",
        "restricted",
        "限定译名|日文词形|允许范围|说明",
    ),
    ("terminology", "exemptions", "禁用词|保留词"),
    ("terminology", "groups", "词组|日文词形"),
    (
        "voices",
        "profiles",
        "角色|身份|常用口吻|情绪与阶段变化|关联名签",
    ),
    ("voices", "addresses", "说话人|日文称呼|对象|对读译法"),
    ("checks", "bindings", "绑定 ID|核对要求"),
    ("checks", "passes", "审次 ID|标题|审校要点"),
    ("checks", "mechanical", "规则 ID|判定|等级|处理"),
    ("decisions", "triggers", "判例 ID|日文触发词|对应小节"),
    ("decisions", "scan", "类别|类型|模式|提示"),
    (
        "h-scene-review",
        "nemu kanae rinne rika natsuki",
        "阶段|连读时的判断",
    ),
    ("h-scene-review", "school", "场景|说话人与转折"),
    ("scenes", "routes", "路线|场号范围"),
    ("scenes", "stages", "阶段|场号范围|剧情|对读重点"),
    ("scenes", "links", "核对方式|事件|对应 key|取舍依据"),
    ("scenes", "segments", "分段|场号|定位"),
];

fn declarations(name: &str, speakers: &[&str]) -> BTreeMap<String, &'static str> {
    let mut result = BTreeMap::new();
    for &(file, ids, header) in TABLES {
        if name == format!("{file}.md") {
            for id in ids.split_whitespace() {
                result.insert(format!("{file}.{id}"), header);
            }
        }
    }
    if name == "voice-decisions.md" {
        for who in speakers {
            result.insert(format!("voice.cases speaker={who}"), "场景|类型|审校要点");
        }
    }
    if name == "scenes.md" {
        for i in 1..=17 {
            result.insert(
                format!("scenes.index.seg{i:02}"),
                "场景|H 行|主要说话人|样例 key",
            );
            if i != 1 {
                result.insert(format!("scenes.focus.seg{i:02}"), "场景|类型|事件|审校要点");
            }
        }
    }
    result
}

pub(in crate::review) fn section(line: &str) -> Option<&str> {
    let id = line.strip_prefix("<!-- yu:table ")?.strip_suffix(" -->")?;
    match id {
        "voices.profiles" => Some("主要角色"),
        "checks.bindings" => Some("名签与选项"),
        "checks.passes" => Some("审校提示"),
        "checks.mechanical" => Some("机械检查契约"),
        "voices.addresses" => Some("称呼对读"),
        "decisions.triggers" => Some("日文判例索引"),
        _ => id
            .strip_prefix("voice.cases speaker=")
            .or_else(|| id.strip_prefix("scenes.index."))
            .or_else(|| id.strip_prefix("scenes.focus.")),
    }
}

fn cells(line: &str) -> Option<Vec<&str>> {
    Some(
        line.strip_prefix('|')?
            .strip_suffix('|')?
            .split('|')
            .map(str::trim)
            .collect(),
    )
}

fn table(
    lines: &[&str],
    first: usize,
    end: usize,
    header: &str,
    starts: &BTreeSet<usize>,
    file: &str,
    errors: &mut Vec<String>,
) {
    let columns: Vec<_> = header.split('|').collect();
    let Some(begin) = (first..end).find(|&i| !lines[i].trim().is_empty()) else {
        errors.push(format!("{file}:{first} empty table"));
        return;
    };
    let last = (begin..end)
        .rfind(|&i| !lines[i].trim().is_empty())
        .unwrap();
    if !starts.contains(&begin) || last < begin + 2 {
        errors.push(format!(
            "{file}:{} [TR101] requires a GitHub-recognizable header, separator row, and data row",
            begin + 1
        ));
    }
    for i in begin..=last {
        let at = format!("{file}:{}", i + 1);
        let Some(values) = cells(lines[i]) else {
            errors.push(format!(
                "{at} [TR102] table rows must start and end with | and must not wrap inside a cell"
            ));
            continue;
        };
        if values.len() != columns.len()
            || values.iter().any(|c| c.trim_matches('`').trim().is_empty())
            || lines[i].contains("\\|")
        {
            errors.push(format!(
                "{at} [TR103] requires {} non-empty fields; use full-width ｜ inside cells: {header}",
                columns.len()
            ));
            continue;
        }
        if i == begin {
            if values != columns {
                errors.push(format!("{at} [TR104] expected header {header}"));
            }
        } else if i == begin + 1 {
            if !values.iter().all(|s| {
                let d = s.strip_prefix(':').unwrap_or(s);
                let d = d.strip_suffix(':').unwrap_or(d);
                d.len() >= 3 && d.bytes().all(|b| b == b'-')
            }) {
                errors.push(format!("{at} [TR105] invalid separator row"));
            }
        } else {
            if lines[i].trim_matches(['|', '-', ':', ' ']).is_empty()
                || starts.contains(&i)
                || values == columns
            {
                errors.push(format!(
                    "{at} [TR106] extra header or separator row inside table"
                ));
            }
            for (col, value) in columns.iter().zip(&values) {
                if *col == "级别" && !matches!(*value, "固定" | "参考" | "复核" | "禁用")
                {
                    errors.push(format!(
                        "{at} [TR107] unknown level {value}; expected 固定, 参考, 复核, or 禁用"
                    ));
                }
                if matches!(
                    *col,
                    "译法" | "对读译法" | "日文词形" | "保留词" | "日文触发词" | "关联名签"
                ) {
                    let sep = if matches!(*col, "译法" | "对读译法" | "保留词") {
                        '／'
                    } else {
                        '、'
                    };
                    let mut unique = BTreeSet::new();
                    if value
                        .split(sep)
                        .any(|v| v.trim().is_empty() || v != v.trim() || !unique.insert(v))
                    {
                        errors.push(format!(
                            "{at} [TR108] {col} has empty fields, spaces, or duplicates: {value}"
                        ));
                    }
                }
                if matches!(*col, "场号范围" | "场号" | "场景" | "阶段")
                    && (file.ends_with("scenes.md") && *col != "阶段"
                        || file.ends_with("h-scene-review.md"))
                {
                    static SCOPE: LazyLock<Regex> = LazyLock::new(|| {
                        Regex::new(
                            r"^s?[0-9]+(?:[–-]s?[0-9]+)?(?:(?:、| → )s?[0-9]+(?:[–-]s?[0-9]+)?)*$",
                        )
                        .unwrap()
                    });
                    if !SCOPE.is_match(value)
                        || value
                            .split(['、', '→'])
                            .any(|part| numbers(&part.replace('s', "")).is_empty())
                    {
                        errors.push(format!("{at} [TR109] invalid scene range {value}"));
                    }
                }
            }
        }
    }
}

fn examples(raw: &str, speakers: &[&str], errors: &mut Vec<String>) {
    let anchor = Regex::new(
        r"^- `word:s[0-9]+:pc[0-9]+`(?:(?:、| 与 |＋)`word:s[0-9]+:pc[0-9]+`|–`pc[0-9]+`)*$",
    )
    .unwrap();
    let mut owner = None;
    let mut positive = None;
    let mut quotes = 0;
    let mut total = 0;
    for (i, line) in raw.lines().chain(["## "]).enumerate() {
        let bad = |msg: &str| format!("examples.md:{} [TR120] {msg}", i + 1);
        if let Some(name) = line.strip_prefix("## ") {
            if owner.is_some() && (positive != Some(false) || quotes != 1) {
                errors.push(bad(
                    "each character needs a positive example and one constructed counterexample",
                ));
            }
            if !name.is_empty() && !speakers.contains(&name) {
                errors.push(bad("character not registered"));
            }
            owner = Some(name);
            positive = None;
            quotes = 0;
            continue;
        }
        if owner.is_none() || line.is_empty() {
            continue;
        }
        match line {
            "### 正例" if positive.is_none() => positive = Some(true),
            "### 反例（构造）" if positive == Some(true) && quotes > 0 => {
                positive = Some(false);
                quotes = 0;
            }
            _ if positive == Some(true) && anchor.is_match(line) => {
                quotes += 1;
                total += 1;
            }
            _ if positive == Some(true)
                && (line.starts_with("  >") || line.starts_with("  ——")) =>
            {
                ()
            }
            _ if positive == Some(false) && line.starts_with("> ") => quotes += 1,
            _ if positive == Some(false) && line.starts_with("问题：") => (),
            _ => errors.push(bad(
                "invalid example coordinates, heading, or quote indentation",
            )),
        }
    }
    let blocks = raw.split("\n- `word:").skip(1);
    for block in blocks {
        let mut body = block
            .lines()
            .skip(1)
            .take_while(|s| s.starts_with("  "))
            .peekable();
        if !body.peek().is_some_and(|s| s.starts_with("  > "))
            || !body
                .by_ref()
                .skip_while(|l| l.starts_with("  >"))
                .next()
                .is_some_and(|l| l.starts_with("  ——") && l.len() > 8)
            || body.next().is_some()
        {
            errors.push(format!(
                "examples.md [TR121] word:{} needs an indented quote and reason",
                block.lines().next().unwrap_or("")
            ));
        }
    }
    if total == 0 || raw.lines().filter(|l| l.starts_with("  ——")).count() != total {
        errors.push("examples.md [TR122] positive example and reason counts do not match".into());
    }
}

fn slug(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ' '))
        .collect::<String>()
        .to_lowercase()
        .replace(' ', "-")
}

pub(super) fn validate(sources: &BTreeMap<String, String>) -> Result<()> {
    let mut errors = vec![];
    let speakers: Vec<_> = sources[&source_path("voices.md")]
        .lines()
        .filter_map(cells)
        .filter(|c| c.len() == 5 && c[0] != "角色" && !c[0].starts_with('-'))
        .map(|c| c[0])
        .collect();
    for (file, raw) in sources {
        let name = file.rsplit('/').next().unwrap();
        let mut expected = declarations(name, &speakers);
        let marked = !expected.is_empty();
        let lines: Vec<_> = raw.lines().collect();
        if !raw.starts_with("# ")
            || lines.iter().filter(|l| l.starts_with("# ")).count() != 1
            || lines.len() < 3
        {
            errors.push(format!(
                "{file}:1 [TR100] requires a unique level-1 heading and body"
            ));
        }
        let offsets: Vec<_> = std::iter::once(0)
            .chain(raw.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        let mut starts = BTreeSet::new();
        let mut comments = BTreeSet::new();
        for (event, span) in Parser::new_ext(raw, Options::ENABLE_TABLES).into_offset_iter() {
            let i = offsets.partition_point(|&n| n <= span.start) - 1;
            match event {
                Event::Start(Tag::Table(_)) => {
                    starts.insert(i);
                }
                Event::Html(_) => {
                    comments.insert(i);
                }
                Event::Start(Tag::Link { dest_url, .. }) if !dest_url.contains("://") => {
                    let (target, anchor) = dest_url.split_once('#').unwrap_or((&dest_url, ""));
                    let source = match target {
                        "" => Some(raw.as_str()),
                        p => sources.get(&source_path(p)).map(String::as_str),
                    };
                    if !source.is_some_and(|s| {
                        anchor.is_empty()
                            || s.lines().any(|l| {
                                l.starts_with('#')
                                    && slug(l.trim_start_matches('#').trim()) == anchor
                            })
                    }) {
                        errors.push(format!("{file}:{} [TR130] broken link {dest_url}", i + 1));
                    }
                }
                _ => (),
            }
        }
        let mut active = None;
        for (i, &line) in lines.iter().enumerate() {
            let at = format!("{file}:{}", i + 1);
            if line.contains(['\u{200b}', '\u{200c}', '\u{200d}', '\u{feff}', '\0'])
                || line.starts_with("<<<<<<<")
                || line.starts_with("=======")
                || line.starts_with(">>>>>>>")
            {
                errors.push(format!(
                    "{at} zero-width character or merge-conflict marker"
                ));
            }
            if let Some(id) = line
                .strip_prefix("<!-- yu:table ")
                .and_then(|s| s.strip_suffix(" -->"))
            {
                if active.is_some() || !comments.contains(&i) {
                    errors.push(format!(
                        "{at} [TR110] declaration nested or hidden by Markdown"
                    ));
                }
                if let Some(header) = expected.remove(id) {
                    active = Some((i + 1, header));
                } else {
                    errors.push(format!(
                        "{at} [TR111] unknown or duplicate declaration {id}"
                    ));
                }
            } else if line == "<!-- yu:end -->" {
                if let Some((begin, header)) = active.take() {
                    table(&lines, begin, i, header, &starts, file, &mut errors);
                } else {
                    errors.push(format!("{at} [TR112] extra yu:end"));
                }
                if !comments.contains(&i) {
                    errors.push(format!(
                        "{at} [TR113] blank line required before end marker"
                    ));
                }
            } else if line.trim_start().starts_with("<!-- yu:")
                || (active.is_none()
                    && marked
                    && (line.trim().starts_with('|') || starts.contains(&i)))
            {
                errors.push(format!("{at} [TR114] undeclared table or invalid marker"));
            }
        }
        if active.is_some() {
            errors.push(format!("{file} [TR115] missing yu:end"));
        }
        for id in expected.keys() {
            errors.push(format!("{file} [TR116] missing yu:table {id}"));
        }
        if name == "examples.md" {
            examples(raw, &speakers, &mut errors);
        }
    }
    ensure!(
        errors.is_empty(),
        "Markdown contract errors ({}):\n{}",
        errors.len(),
        errors.into_iter().take(30).collect::<Vec<_>>().join("\n")
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_documents_reject_silent_row_loss_and_invalid_references() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let mut sources = Index::load(&root)?.sources;
        for (file, needle, bad, code) in [
            ("glossary.md", "| 高遠恵輔 |", " 高遠恵輔 |", "TR102"),
            (
                "glossary.md",
                "| 高遠恵輔 |",
                "| 高遠恵輔 | 多余 |",
                "TR103",
            ),
            ("glossary.md", "| 日文 | 译法 |", "| 原词 | 译法 |", "TR104"),
            (
                "glossary.md",
                "glossary.people",
                "glossary.address",
                "TR111",
            ),
            ("glossary.md", "| 固定 |", "| 强制 |", "TR107"),
            ("examples.md", "  > ", "> ", "TR120"),
            ("scenes.md", "#逐句关联", "#不存在", "TR130"),
            ("checks.md", "<!-- yu:end -->", "", "TR110"),
            ("voices.md", "voices.profiles", "voices.missing", "TR111"),
        ] {
            let path = source_path(file);
            let original = sources[&path].clone();
            sources.insert(path.clone(), original.replacen(needle, bad, 1));
            let error = validate(&sources).unwrap_err().to_string();
            assert!(error.contains(code) && error.contains(file), "{error}");
            sources.insert(path, original);
        }
        Ok(())
    }
}
