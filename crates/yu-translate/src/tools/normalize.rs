use std::sync::LazyLock;

use anyhow::Result;
use anyhow::ensure;
use regex::Regex;
use serde_json::json;

use crate::review::serialize;
use crate::tools::Project;
use crate::tools::changes;
use crate::tools::flag;
use crate::tools::read;

static DASH: LazyLock<Regex> = LazyLock::new(|| Regex::new("[‐‒–—―─]+").expect("static regex pattern is valid"));
static ELL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"…+|\.{2,}|···+").expect("static regex pattern is valid"));
static QUESTION: LazyLock<Regex> = LazyLock::new(|| Regex::new("(！+)(？+)").expect("static regex pattern is valid"));
fn cjk(c: char) -> bool {
    matches!(c,'\u{3400}'..='\u{4dbf}'|'一'..='鿿'|'\u{f900}'..='\u{faff}')
}
pub(crate) fn spacing(s: &str) -> String {
    let mut prev = ' ';
    let mut out = String::new();
    for c in s.chars() {
        if (cjk(c) && prev.is_ascii_alphanumeric()) || (cjk(prev) && c.is_ascii_alphanumeric()) {
            out.push(' ');
        }
        out.push(c);
        prev = c;
    }
    out
}

pub fn spacing_needed(s: &str) -> bool {
    let mut prev = ' ';
    s.chars().any(|c| {
        let hit = (cjk(c) && prev.is_ascii_alphanumeric()) || (cjk(prev) && c.is_ascii_alphanumeric());
        prev = c;
        hit
    })
}

fn punctuation(s: &str) -> String {
    let folded = DASH.replace_all(s, "——");
    let t = ELL.replace_all(&folded, "……");
    let mut result = t
        .replace("……。", "……")
        .replace('「', "“")
        .replace('」', "”")
        .replace('『', "‘")
        .replace('』', "’");
    while result.contains("！？") {
        result = QUESTION.replace_all(&result, "$2$1").into_owned();
    }
    result
        .chars()
        .map(|c| {
            if matches!(c,'Ａ'..='Ｚ'|'ａ'..='ｚ'|'０'..='９') || "％＆＠＃＊＋－＝＼＄".contains(c) {
                char::from_u32(c as u32 - 0xfee0).unwrap_or(c)
            } else {
                c
            }
        })
        .collect()
}
pub(super) fn decision(text: &str) -> Result<String> {
    let t = format(text, true, true);
    for (l, r) in [('“', '”'), ('‘', '’')] {
        if t.contains(l) && t.contains(r) {
            ensure!(t.matches(l).count() == t.matches(r).count(), "unbalanced quotes");
        }
    }
    Ok(t)
}
pub fn format(s: &str, space: bool, punct: bool) -> String {
    let pure = s
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "·・－—–-.　 ".contains(c));
    let t = if punct && !pure { punctuation(s) } else { s.to_owned() };
    if space { spacing(&t) } else { t }
}
pub fn run(p: &Project, mut args: Vec<String>) -> Result<i32> {
    let apply = flag(&mut args, "--apply");
    let check = flag(&mut args, "--check");
    let space = !flag(&mut args, "--punctuation-only");
    let punct = !flag(&mut args, "--spacing-only");
    ensure!(
        args.is_empty() && !(apply && check) && (space || punct),
        "normalize [--check | --apply] [--spacing-only | --punctuation-only]"
    );
    let mut paths: Vec<_> = crate::GROUPS.iter().map(|g| p.group(g, "")).collect();
    paths.extend(p.ids()?.iter().map(|&sid| p.scene(sid, "")));
    let mut pending = vec![];
    let mut count = 0;
    for path in paths {
        let mut rows = read(&path)?;
        let initial = count;
        for row in &mut rows {
            for field in ["translation", "match_translation", "name_translation"] {
                if let Some(old) = row[field].as_str() {
                    let new = format(old, space, punct);
                    if old != new {
                        row[field] = json!(new);
                        count += 1;
                    }
                }
            }
        }
        if count != initial {
            pending.push((path, serialize(&rows)));
        }
    }
    let n = pending.len();
    if apply {
        changes(pending)?;
    }
    println!(
        "{}: {count} translations, {n} files",
        if apply { "modified" } else { "needs changes" }
    );
    Ok(i32::from(!apply && count > 0))
}
