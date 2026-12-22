use std::collections::HashSet;
use std::sync::LazyLock;

use anyhow::Result;
use anyhow::ensure;
use regex::Regex;

use crate::review::field;
use crate::review::key;
use crate::tools::Project;
use crate::tools::Versions;
use crate::tools::cut;
use crate::tools::get;
use crate::tools::read;
use crate::tools::val;

const NAMES: [(&str, &str); 11] = [
    ("恵輔", "惠辅"),
    ("合歓", "合欢"),
    ("叶", "叶"),
    ("凛音", "凛音"),
    ("梨香", "梨香"),
    ("菜月", "菜月"),
    ("都子", "都子"),
    ("白夜", "白夜"),
    ("蒔羽", "莳羽"),
    ("蓮", "莲"),
    ("聖", "圣"),
];
fn numbers(s: &str) -> HashSet<String> {
    static NUM: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new("[0-9０-９]+|[〇零一二两三四五六七八九十百]+").expect("static regex pattern is valid")
    });
    let s = s.replace("二の腕", "");
    NUM.find_iter(&s)
        .map(|m| {
            let t = m.as_str();
            let digit = |x: &str| match x {
                "零" => Some(0),
                "两" => Some(2),
                _ if x.chars().count() == 1 => "〇一二三四五六七八九".chars().position(|c| x.starts_with(c)),
                _ => None,
            };
            if let Some((a, b)) = t.split_once('十') {
                return (digit(a).unwrap_or(1) * 10 + digit(b).unwrap_or(0)).to_string();
            }
            if let Some(n) = digit(t) {
                return n.to_string();
            }
            t.chars()
                .map(|c| {
                    if matches!(c, '０'..='９') {
                        char::from_u32(c as u32 - 0xfee0).unwrap_or(c)
                    } else {
                        c
                    }
                })
                .collect()
        })
        .collect()
}
pub(super) fn scan(sid: u32, v: &Versions, catalog: &crate::terms::Catalog) {
    static JP: LazyLock<Regex> =
        LazyLock::new(|| Regex::new("[ぁ-ゖァ-ヺー「」『』〜・]").expect("static regex pattern is valid"));
    let mut flags = vec![];
    let mut untranslated = 0;
    for (r, j, m, h) in v.entries() {
        for f in catalog.evaluate(key(r), j, m).into_iter().filter(|f| f.violation) {
            flags.push(format!(
                "  [{}] {} · {} · {}",
                f.level.name(),
                key(r),
                f.message(),
                f.doc
            ));
        }
        if j == h && !h.trim().is_empty() {
            untranslated += 1;
        }
        let mut flag = |tag: &str, n| {
            flags.push(format!(
                "  [{tag}] {}\n    JP: {}\n    MT: {}",
                key(r),
                cut(j, n),
                cut(m, n)
            ))
        };
        let jn: Vec<_> = NAMES.iter().filter(|(n, _)| j.contains(n)).collect();
        let cn: Vec<_> = NAMES.iter().filter(|(_, n)| m.contains(n)).collect();
        if jn.len() == 1 && cn.len() == 1 && jn != cn {
            flag("NAME", 40);
        }
        let (a, b) = (numbers(j), numbers(m));
        if !a.is_empty() && !b.is_empty() && a.is_disjoint(&b) {
            flag("NUM", 48);
        }
        let leading = |s: &str| s.chars().take_while(|&c| c == '…').count();
        let (a, b) = (leading(j), leading(m));
        if a > 0 && b > 0 && a.abs_diff(b) >= 4 {
            flag("ELL", 24);
        }
        if JP.is_match(m) {
            flag("JP!", 30);
        }
    }
    println!(
        "## s{sid}: {} keys, HU untranslated={untranslated}, suspected={}",
        v.text.len(),
        flags.len()
    );
    for line in flags {
        println!("{line}");
    }
}
fn negative(j: &str) -> bool {
    static NEG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new("ません|なかった|だめ|駄目|違う|違っ|無理|やめろ|やめて|禁止")
            .expect("static regex pattern is valid")
    });
    NEG.is_match(j)
        || j.char_indices().any(|(i, c)| {
            let before = |excluded: &str| j[..i].ends_with(|x| excluded.contains(x));
            match c {
                'な' => !before("つ") && j[i..].starts_with("ない"),
                'ぬ' => !before("死") && !j[i + c.len_utf8()..].starts_with(|x| "けるぐくいち".contains(x)),
                'ず' => !before("がわ必後なまたうき恥と") && !j[i..].starts_with("ずる"),
                _ => false,
            }
        })
}
fn exempt(j: &str, m: &str) -> bool {
    static PAIRS: LazyLock<Vec<(Regex, Regex)>> = LazyLock::new(|| {
        [
        ("しか|じゃない|ではない|じゃん|はず|わけ|澱み|≫み?ない|ず[ぶぱっぞちゃゅぉお]|(分か|わか)ら(ない|ん)。?$|の分から|か分から|相変わらず|あいかわらず",""),
        ("(情け|仕方|しかた|しょう|みっとも|くだら|勿体|危|違い|つまら|ぎこち)が?ない|要らない|何でもない|(情け|みっとも|勿体)なかった|(て|が)ならない|たまらない|おかしく?ない|かねない",""),
        ("なければ|なくちゃ|ないといけ","必须|要|得|不然|不能"),("ざるを得|ずには|ないではいられ","忍不住|不由|不得"),
        ("(ないのか|ないか)[」』…。！？　 ]*$","[？?]"),("やめろ|やめて","住手|住口|停|算了"),("滅多にない","难得|少有|罕见"),
        ("変わらない","一样|依旧|照旧|如常"),("(ひど|酷)く?ない","过分|太"),("ずっと","比|更"),("かもしれない","也许|可能|或许|说不定|怕是"),
        ("なくては(ならない)?|ないと(いけ|だめ)?","必须|得|要|才行|不然|不能|只好|不得不"),("(ない|んか)(よな)?…*(だろうか)?[」』。！？　 ]*$","[吧吗呢么对]|还能|再"),
        ("変わりはない","依然|依旧|照旧"),("こと(も|は)?ない","必|何|曾|首次|头一回|第一次"),
    ].into_iter().map(|(a,b)|(Regex::new(a).expect("static regex pattern is valid"),Regex::new(b).expect("static regex pattern is valid"))).collect()
    });
    let n = j.chars().count();
    (n <= 40 && j.chars().filter(|&c| "ぁぃぅぇぉっー぀-ゖァ-ヺ".contains(c)).count() * 10 > n * 7)
        || PAIRS.iter().any(|(a, b)| a.is_match(j) && b.is_match(m))
}
fn negation(j: &str, m: &str) -> Option<&'static str> {
    static CN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new("[不没别无非未莫休岂少]|哪里|怎么可|谁能|何曾|错[了世]|难以|难掩")
            .expect("static regex pattern is valid")
    });
    if !negative(j) || CN.is_match(m) || exempt(j, m) {
        return None;
    }
    let tail = j.trim_end_matches(|c| "」』…。！？　".contains(c));
    let i = tail.char_indices().rev().nth(5).map_or(0, |(i, _)| i);
    if negative(&tail[i..]) {
        Some("T1")
    } else if m.chars().count() > 20 {
        Some("T2")
    } else {
        None
    }
}
fn direction(j: &str, m: &str) -> Option<&'static str> {
    static PASS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new("される|された|れている|れていた|られる|られた").expect("static regex pattern is valid")
    });
    static CAUS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new("させる|させた|させて|せる|せろ|せよ").expect("static regex pattern is valid"));
    if m.chars().count() < 14 {
        return None;
    }
    if PASS.is_match(j)
        && !m.contains(['被', '受', '遭', '挨', '让', '给', '由'])
        && !m.contains("获得")
        && !m.contains("得到")
    {
        Some("PASS")
    } else if CAUS.is_match(j) && !m.contains(['让', '使', '叫', '令', '请', '给', '要']) {
        Some("CAUS")
    } else {
        None
    }
}
pub(super) fn run(p: &Project, kind: &str, ids: Vec<u32>) -> Result<()> {
    ensure!(matches!(kind, "negation" | "direction"), "proof negation|direction");
    let mut total = 0;
    let mut first = 0;
    for sid in ids {
        let jp = field(read(&p.scene(sid, ".jp"))?, "japanese");
        for r in read(&p.scene(sid, ""))? {
            let k = key(&r);
            let (j, m) = (get(&jp, k), val(&r, "translation"));
            let tag = if kind == "direction" {
                direction(j, m)
            } else {
                negation(j, m)
            };
            if let Some(tag) = tag {
                total += 1;
                first += usize::from(tag == "T1");
                println!("[{tag}] {k}\n  JP: {}\n  MT: {}", cut(j, 64), cut(m, 64));
            }
        }
    }
    if kind == "direction" {
        println!("# direction candidates={total}");
    } else {
        println!("# negation T1={first} T2={} T3=0", total - first);
    }
    Ok(())
}
