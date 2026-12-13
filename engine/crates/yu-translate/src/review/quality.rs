use super::*;
use encoding_rs::GBK;
use regex::Regex;
use std::sync::LazyLock;

static JP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new("女性器|女性生殖器|乳首|开口具|開口具|铃口|孕种|肉枪|粘膜|粘液|绝叫|闷绝|余裕|快乐凌虐|不错眼|胃袋|颊内|熟成|(?:^|[^学])生肉棒|活肉棒|煽情|扇情|被害者|解放感|假面").unwrap()
});
static KANJI: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new("[濃絶輪涙恥頬髪挿蕩潤絞艶痙攣壺糸顎辺転広宮腸髄圧売剤単実対強後撫軽遠選開閉飲騎続縛縮緩練総編縦結緒発検験変関悪悩痺砕競収処毎揺華覚遅鎖餌抜拠張険隠顔縄臨慣涼渇濁無為犠猶蕭頓拝]").unwrap()
});

fn odd(text: &str, c: char) -> bool {
    text.split(|x| x != c).any(|s| s.chars().count() % 2 != 0)
}

pub fn issues(text: &str, jp: &str) -> BTreeMap<&'static str, &'static str> {
    let mut result = BTreeMap::new();
    let symbols = text
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "·・－—–-.　 ".contains(c));
    for (rule, severity, found) in [
        ("empty", "hard", text.trim().is_empty() && !(jp == "　" && text == jp)),
        (
            "kana",
            "hard",
            text.contains(|c| matches!(c,'ぁ'..='ゖ'|'ァ'..='ヺ'|'ー'|'ㇰ'..='ㇿ')),
        ),
        ("jp_kanji", "hard", KANJI.is_match(text)),
        ("jp_term", "hard", JP.is_match(text)),
        ("jp_quote", "hard", text.contains(['「', '」', '『', '』', '〟', '〝'])),
        ("tilde", "hard", text.contains('～')),
        ("interpunct", "hard", text.contains(['・', '･'])),
        ("note", "hard", text.contains('♪')),
        ("ruby", "hard", text.contains(['≪', '≫'])),
        ("jp_dash", "hard", text.contains(['‐', '‒', '–', '―', '─'])),
        ("odd_dash", "high", odd(text, '—')),
        (
            "ascii_ellipsis",
            "high",
            !symbols && (text.contains("...") || text.contains("···")),
        ),
        ("odd_ellipsis", "high", odd(text, '…')),
        ("bang_before_ques", "high", text.contains("！？")),
        ("ellipsis_period", "medium", text.contains("……。")),
        (
            "fullwidth_alnum",
            "high",
            !symbols
                && text.contains(|c| {
                    matches!(c,'Ａ'..='Ｚ'|'ａ'..='ｚ'|'０'..='９') || "％＆＠＃＊＋－＝＼＄".contains(c)
                }),
        ),
        ("gbk", "hard", GBK.encode(text).2 || text.contains('€')),
        ("newline_tab", "hard", text.contains(['\n', '\r', '\t'])),
        (
            "edge_space",
            "medium",
            text.trim_start_matches('　').trim() != text.trim_start_matches('　'),
        ),
        (
            "block_count",
            "high",
            !jp.is_empty() && text.matches('■').count() != jp.matches('■').count(),
        ),
    ] {
        if found {
            result.insert(rule, severity);
        }
    }
    result
}

pub fn id(sid: &str, key: &str, rule: &str) -> String {
    format!("qa:{sid}:{key}:{rule}")
}
pub fn validate(scene: &model::Scene, key: &str, text: &str, dispositions: &Value) -> Result<()> {
    let jp = scene.jp.get(key).map_or("", String::as_str);
    for (rule, severity) in issues(text, jp) {
        let status = &dispositions[id(&scene.id, key, rule)];
        let resolved = matches!(
            status.as_str().or_else(|| status["status"].as_str()),
            Some("false-positive" | "intentional")
        );
        let contract = super::documents::policy()["contractRules"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == rule);
        ensure!(
            !contract && severity != "hard" && (severity != "high" || resolved),
            "提交阻断约束：{key} · {rule}"
        );
    }
    Ok(())
}
