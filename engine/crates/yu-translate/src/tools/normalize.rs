use super::*;

static DASH: LazyLock<Regex> = LazyLock::new(|| Regex::new("[‐‒–—―─]+").unwrap());
static ELL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"…+|\.{2,}|···+").unwrap());
static QUESTION: LazyLock<Regex> = LazyLock::new(|| Regex::new("(！+)(？+)").unwrap());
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
fn punctuation(s: &str) -> String {
    let folded = DASH.replace_all(s, "——");
    let t = ELL.replace_all(&folded, |m: &regex::Captures| {
        let len = m[0].chars().count();
        let n = if m[0].starts_with('…') { len } else { (len / 2).max(1) };
        "…".repeat(n.next_multiple_of(2))
    });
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
                char::from_u32(c as u32 - 0xfee0).unwrap()
            } else {
                c
            }
        })
        .collect()
}
pub(super) fn decision(text: &str) -> Result<String> {
    let t = punctuation(text);
    ensure!(!t.trim().is_empty() && t == t.trim(), "决策为空或含首尾空白");
    ensure!(
        !t.contains(['\t', '\n', '\r', '~', '～', '・', '･', '〟', '〝', '♪', '≪', '≫']),
        "含禁用符号或换行"
    );
    let issues = crate::review::issues(&t, "");
    ensure!(!issues.contains_key("kana"), "含假名");
    ensure!(!issues.contains_key("gbk"), "GBK 不可编码");
    for (l, r) in [('“', '”'), ('‘', '’')] {
        if t.contains(l) && t.contains(r) {
            ensure!(t.matches(l).count() == t.matches(r).count(), "引号不配平");
        }
    }
    Ok(t)
}
pub(super) fn format(s: &str, space: bool, punct: bool) -> String {
    let pure = s
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "·・－—–-.　 ".contains(c));
    let t = if punct && !pure { punctuation(s) } else { s.to_owned() };
    if space {
        spacing(&t)
    } else {
        t
    }
}
pub(super) fn run(p: &Project, mut args: Vec<String>) -> Result<i32> {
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
        "{}: {count} 条译文, {n} 个文件",
        if apply { "已修改" } else { "待修改" }
    );
    Ok(i32::from(!apply && count > 0))
}
