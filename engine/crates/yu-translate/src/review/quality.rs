use regex::Regex;
use std::sync::LazyLock;

// Every BMP scalar value the GBK output encoding can represent, asked of the encoder once.
static GBK: LazyLock<Box<[u64]>> = LazyLock::new(|| {
    let mut table = vec![0u64; 1024].into_boxed_slice();
    for cp in 0..=0xffffu32 {
        if let Some(ch) = char::from_u32(cp) {
            let (_, _, errors) = encoding_rs::GBK.encode(&ch.to_string());
            if !errors {
                table[(cp >> 6) as usize] |= 1 << (cp & 63);
            }
        }
    }
    table
});

fn outside_gbk(text: &str) -> bool {
    text.chars().any(|c| {
        let cp = c as u32;
        cp > 0xffff || GBK[(cp >> 6) as usize] & (1 << (cp & 63)) == 0
    })
}

static KANJI: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new("[陰亀濃絶輪涙恥頬髪挿蕩潤絞艶痙攣壺糸顎辺転広宮腸髄圧売剤単実対強後撫軽遠選開閉飲騎続縛縮緩練総編縦結緒発検験変関悪悩痺砕競収処毎揺華覚遅鎖餌抜拠張険隠顔縄臨慣涼渇濁無為犠猶蕭頓拝]").unwrap()
});

fn wrong_length(text: &str, c: char) -> bool {
    text.split(|x| x != c)
        .any(|s| !s.is_empty() && s.chars().count() != 2)
}

pub fn issues(text: &str, jp: &str) -> std::collections::BTreeSet<&'static str> {
    checks(text, jp)
        .into_iter()
        .filter_map(|(rule, hit)| hit.then_some(rule))
        .collect()
}
pub fn checks(text: &str, jp: &str) -> Vec<(&'static str, bool)> {
    let symbols = text
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "·・－—–-.　 ".contains(c));
    let dialogue_end = text
        .split_once("：“")
        .and_then(|(_, t)| t.strip_suffix('”'))
        .is_some_and(|body| {
            !body
                .trim_end_matches('’')
                .ends_with(['。', '？', '！', '…', '—', '☆'])
        });
    vec![
        ("dialogue_end", dialogue_end),
        (
            "empty",
            text.trim().is_empty() && !(jp == "　" && text == jp),
        ),
        (
            "kana",
            text.contains(|c| matches!(c,'ぁ'..='ゖ'|'ァ'..='ヺ'|'ー'|'ㇰ'..='ㇿ')),
        ),
        ("jp_kanji", KANJI.is_match(text)),
        ("spacing", crate::tools::spacing_needed(text)),
        (
            "jp_quote",
            text.contains(['「', '」', '『', '』', '〟', '〝']),
        ),
        ("tilde", text.contains(['~', '～', '〜'])),
        ("interpunct", text.contains(['・', '･'])),
        ("note", text.contains('♪')),
        ("ruby", text.contains(['≪', '≫'])),
        ("jp_dash", text.contains(['‐', '‒', '–', '―', '─'])),
        ("odd_dash", !symbols && wrong_length(text, '—')),
        (
            "ascii_ellipsis",
            !symbols && (text.contains("...") || text.contains("···")),
        ),
        ("odd_ellipsis", wrong_length(text, '…')),
        ("bang_before_ques", text.contains("！？")),
        ("ellipsis_period", text.contains("……。")),
        (
            "fullwidth_alnum",
            !symbols
                && text.contains(|c| {
                    matches!(c,'Ａ'..='Ｚ'|'ａ'..='ｚ'|'０'..='９')
                        || "％＆＠＃＊＋－＝＼＄".contains(c)
                }),
        ),
        ("gbk", outside_gbk(text) || text.contains('€')),
        ("newline_tab", text.contains(['\n', '\r', '\t'])),
        (
            "edge_space",
            text.trim_start_matches('　').trim() != text.trim_start_matches('　'),
        ),
        (
            "block_count",
            !jp.is_empty() && text.matches('■').count() != jp.matches('■').count(),
        ),
    ]
}

pub fn id(sid: &str, key: &str, rule: &str) -> String {
    format!("qa:{sid}:{key}:{rule}")
}
