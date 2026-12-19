use yu_font::code;
use yu_font::source::FaceOrigin;
use yu_font::source::FontSource;
use yu_font::source::*;

#[test]
fn engine_font_name_folds_fullwidth_ascii() {
    assert_eq!(normalize_name("ＭＳ ゴシック"), normalize_name("ＭＳ　ゴシック"));
    assert_eq!(normalize_name("ＭＳ Ｐゴシック"), "mspゴシック");
    assert_ne!(normalize_name("ＭＳ 明朝"), normalize_name("ＭＳ ゴシック"));
}

#[test]
fn kern_format0_parser_reads_a_pair() {
    let mut t = Vec::new();
    t.extend_from_slice(&0u16.to_be_bytes());

    t.extend_from_slice(&1u16.to_be_bytes());

    t.extend_from_slice(&0u16.to_be_bytes());

    t.extend_from_slice(&20u16.to_be_bytes());

    t.extend_from_slice(&0x0001u16.to_be_bytes());

    t.extend_from_slice(&1u16.to_be_bytes());

    t.extend_from_slice(&0u16.to_be_bytes());

    t.extend_from_slice(&0u16.to_be_bytes());

    t.extend_from_slice(&0u16.to_be_bytes());

    t.extend_from_slice(&1u16.to_be_bytes());

    t.extend_from_slice(&2u16.to_be_bytes());

    t.extend_from_slice(&(-50i16).to_be_bytes());

    assert_eq!(parse_kern_format0(&t, 1, 2), Some(-50));
    assert_eq!(parse_kern_format0(&t, 1, 3), None);
}

#[test]
fn bad_font_bytes_are_a_diag_not_a_panic() {
    let err = FontSource::from_bytes(vec![0u8; 32], FaceOrigin::Embedded).unwrap_err();
    assert_eq!(err.code, code::font::BAD_FACE);
}
