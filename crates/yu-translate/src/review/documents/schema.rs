mod table;
use table::table;
mod validate;
pub use validate::validate;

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
