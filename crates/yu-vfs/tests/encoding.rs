#![allow(clippy::unwrap_used)]

use yu_vfs::encoding::TextEncoding;
use yu_vfs::encoding::detect;

#[test]
fn bom_forces_utf8() {
    let decision = detect("\u{feff}日本語".as_bytes(), None);
    assert_eq!(decision.encoding, TextEncoding::Utf8);
    assert!(decision.bom && decision.decisive);
}

#[test]
fn ascii_is_deterministic_and_defaults_to_cp932() {
    let a = detect(b"ysbin/yst00001.ybn", None);
    let b = detect(b"ysbin/yst00001.ybn", None);
    assert_eq!(a, b, "detection must be deterministic");
    assert_eq!(a.encoding, TextEncoding::Cp932);

    assert!(!a.only_candidate);
    assert_eq!(a.evidence_line(), b.evidence_line());
}

#[test]
fn utf8_japanese_is_utf8() {
    let decision = detect("こんにちは世界".as_bytes(), None);
    assert_eq!(decision.encoding, TextEncoding::Utf8);
    assert!(decision.decisive);
}

#[test]
fn cp932_fullwidth_kana_wins() {
    let bytes = [0x82, 0xb1, 0x82, 0xf1, 0x82, 0xc9, 0x82, 0xbf, 0x82, 0xcd];
    let decision = detect(&bytes, None);
    assert_eq!(decision.encoding, TextEncoding::Cp932);
    let cp = &decision.scores[1];
    assert_eq!(cp.fullwidth_kana, 5);
    assert_eq!(cp.invalid, 0);
}

#[test]
fn gbk_long_hanzi_text_prefers_gbk() {
    let bytes = [0xd6, 0xd0, 0xce, 0xc4, 0xb2, 0xe2, 0xca, 0xd4];
    let decision = detect(&bytes, None);
    assert_eq!(decision.encoding, TextEncoding::Gbk);
    let gbk = &decision.scores[2];
    assert_eq!(gbk.invalid, 0);
    assert_eq!(gbk.cjk, 4);
}

#[test]
fn explicit_preference_breaks_near_ties() {
    let bytes = [0xd6, 0xd0, 0xce, 0xc4];
    let with_pref = detect(&bytes, Some(TextEncoding::Gbk));
    assert_eq!(with_pref.encoding, TextEncoding::Gbk);
}

#[test]
fn invalid_sequences_are_counted() {
    let decision = detect(&[0x81, 0x20, 0xff, 0x00], None);
    assert!(decision.scores.iter().any(|s| s.invalid > 0));
    assert!(!decision.decisive);
}

#[test]
fn scores_cover_every_candidate_in_fixed_order() {
    let decision = detect(b"plain text", None);
    let order: Vec<TextEncoding> = decision.scores.iter().map(|s| s.encoding).collect();
    assert_eq!(order, TextEncoding::CANDIDATES.to_vec());
}

#[test]
fn evidence_line_is_stable() {
    let decision = detect(b"abc", None);
    assert_eq!(decision.evidence_line(), detect(b"abc", None).evidence_line());
    assert!(decision.evidence_line().starts_with("encoding=cp932"));
}
