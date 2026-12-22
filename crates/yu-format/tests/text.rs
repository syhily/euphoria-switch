#![allow(clippy::unwrap_used)]

use yu_format::codec::Codec;
use yu_format::text::CodecConfig;
use yu_format::text::StringDomain;
use yu_format::text::TextCodec;
use yu_format::text::TunnelTable;
use yu_format::text::idx_to_code_point;

#[test]
fn gbk_and_cp932_step_differ_on_halfwidth_range() {
    let bytes = [0xa1, 0x41];
    assert_eq!(Codec::Gbk.char_len_at(&bytes, 0), 2);
    assert_eq!(Codec::Cp932.char_len_at(&bytes, 0), 1);
}

#[test]
fn tunnel_pair_wins_over_cp932() {
    let tunnel = TunnelTable::from_pairs([([0xf0, 0x40], '中')]).unwrap();
    let pair = [0xf0, 0x40];
    let text = TextCodec::with_tunnel(Codec::Cp932, &tunnel);
    assert_eq!(text.decode_char(&pair), Some('中'));
    let (chars, invalid) = text.decode_lossy(&pair);
    assert_eq!(chars, vec!['中']);
    assert_eq!(invalid, 0);

    let (_, invalid) = TextCodec::new(Codec::Cp932).decode_lossy(&pair);
    assert!(invalid > 0);
}

#[test]
fn tunnel_handles_non_bmp_characters() {
    let table = TunnelTable::from_pairs([([0xf0, 0x40], '中'), ([0xf0, 0x41], '𠀀')]).unwrap();
    assert_eq!(table.len(), 2);
    assert_eq!(table.encode_char('𠀀'), Some([0xf0, 0x41]));
    assert_eq!(table.char_for([0xf0, 0x41]), Some('𠀀'));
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
