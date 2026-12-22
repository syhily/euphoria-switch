#![allow(clippy::unwrap_used)]

use yu_format::codec::Codec;
use yu_format::text::CharMap;
use yu_format::text::CodecConfig;
use yu_format::text::StringDomain;
use yu_format::text::TextCodec;
use yu_format::text::TextRule;
use yu_format::text::TextTransform;
use yu_format::text::TunnelTable;
use yu_format::text::idx_to_code_point;

fn utf16le(chars: &[char]) -> Vec<u8> {
    let mut out = Vec::new();
    for &ch in chars {
        let mut buf = [0u16; 2];
        for unit in ch.encode_utf16(&mut buf) {
            out.extend_from_slice(&unit.to_le_bytes());
        }
    }
    out
}

#[test]
fn gbk_and_cp932_step_differ_on_halfwidth_range() {
    let bytes = [0xa1, 0x41];
    assert_eq!(Codec::Gbk.char_len_at(&bytes, 0), 2);
    assert_eq!(Codec::Cp932.char_len_at(&bytes, 0), 1);
}

#[test]
fn tunnel_pair_wins_over_cp932() {
    let tunnel = TunnelTable::from_bytes(&utf16le(&['中', '文'])).unwrap();
    let pair = idx_to_code_point(0);
    let text = TextCodec::with_tunnel(Codec::Cp932, &tunnel);
    assert_eq!(text.decode_char(&pair), Some('中'));
    let (chars, invalid) = text.decode_lossy(&pair);
    assert_eq!(chars, vec!['中']);
    assert_eq!(invalid, 0);

    let (_, invalid) = TextCodec::new(Codec::Cp932).decode_lossy(&pair);
    assert!(invalid > 0);
}

#[test]
fn tunnel_parses_surrogate_pairs() {
    let table = TunnelTable::from_bytes(&utf16le(&['中', '𠀀'])).unwrap();
    assert_eq!(table.len(), 2);
    assert_eq!(table.chars(), &['中', '𠀀']);
}

#[test]
fn tunnel_from_pairs_roundtrips_encode() {
    let pairs = [([0xf0, 0x40], '中'), ([0xf0, 0x41], '文')];
    let table = TunnelTable::from_pairs(pairs).unwrap();
    assert_eq!(table.encode_char('中'), Some([0xf0, 0x40]));
    assert_eq!(table.encode_char('文'), Some([0xf0, 0x41]));
    assert_eq!(table.char_for([0xf0, 0x41]), Some('文'));
    assert_eq!(table.pairs().count(), 2);
    let codec = TextCodec::with_tunnel(Codec::Cp932, &table);
    assert_eq!(codec.decode_lossy(&[0xf0, 0x40]), (vec!['中'], 0));
}

#[test]
fn tunnel_from_pairs_rejects_bad_and_duplicate_pairs() {
    assert!(TunnelTable::from_pairs([([0x20, 0x40], '中')]).is_err());
    assert!(TunnelTable::from_pairs([([0xf0, 0x40], '中'), ([0xf0, 0x40], '文')]).is_err());
}

#[test]
fn tunnel_from_pairs_accepts_official_low_trail() {
    let pair = idx_to_code_point(0);
    let table = TunnelTable::from_pairs([(pair, '这')]).unwrap();
    assert_eq!(table.encode_char('这'), Some(pair));
    assert_eq!(table.char_for(pair), Some('这'));
}

#[test]
fn codec_encode_char_covers_ascii_and_double_byte() {
    assert_eq!(Codec::Cp932.encode_char('A'), Some(0x41));
    assert!(Codec::Cp932.encode_char('あ').is_some());
    assert!(Codec::Gbk.encode_char('中').is_some());
    assert!(Codec::Gbk.encode_char('𠀀').is_none());
}

#[test]
fn codec_config_domains() {
    let cfg = CodecConfig {
        script: Codec::Gbk,
        text: Codec::Cp932,
        name: Codec::Cp932,
    };
    assert_eq!(cfg.for_domain(StringDomain::Script), Codec::Gbk);
    assert_eq!(cfg.for_domain(StringDomain::Text), Codec::Cp932);
}

#[test]
fn char_map_and_text_rules_compose() {
    let map = CharMap::from_pairs("abc", "甲乙丙").unwrap();
    assert_eq!(map.len(), 3);
    assert_eq!(map.map_str("abc"), "甲乙丙");
    let transform = TextTransform {
        rules: vec![
            TextRule::ReplaceChars(map),
            TextRule::ReplaceFull(vec![("XYZ".to_string(), "整串替换".to_string())]),
            TextRule::ReplaceSubstring(vec![("foo".to_string(), "bar".to_string())]),
        ],
    };
    assert_eq!(transform.apply("XYZ"), "整串替换");
    assert_eq!(transform.apply("abcfoo"), "甲乙丙bar");
    assert_eq!(
        transform.apply_chars("abc".chars().collect()),
        "甲乙丙".chars().collect::<Vec<_>>()
    );
}

#[test]
fn char_map_rejects_length_mismatch() {
    assert!(CharMap::from_pairs("東絲", "东").is_err());
}
