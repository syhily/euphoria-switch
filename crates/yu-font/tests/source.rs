#![allow(clippy::unwrap_used)]

use yu_font::code;
use yu_font::face::FaceOrigin;
use yu_font::source::FontSource;
use yu_font::source::normalize_name;

#[test]
fn engine_font_name_folds_fullwidth_ascii() {
    assert_eq!(normalize_name("ＭＳ ゴシック"), normalize_name("ＭＳ　ゴシック"));
    assert_eq!(normalize_name("ＭＳ Ｐゴシック"), "mspゴシック");
    assert_ne!(normalize_name("ＭＳ 明朝"), normalize_name("ＭＳ ゴシック"));
}

#[test]
fn bad_font_bytes_are_a_diag_not_a_panic() {
    let err = FontSource::from_bytes(vec![0u8; 32], FaceOrigin::Embedded).unwrap_err();
    assert_eq!(err.code, code::font::BAD_FACE);
}

#[test]
fn families_from_bytes_matches_fontdb_and_reads_ttf_names_without_copying() {
    let fonts: [(&str, &[u8]); 3] = [
        ("MiSans", yu_test_support::repo_bytes!("/localization/fonts/MiSans.ttf")),
        (
            "OPPOSans",
            yu_test_support::repo_bytes!("/localization/fonts/OPPOSans.ttf"),
        ),
        (
            "OPPOSerif",
            yu_test_support::repo_bytes!("/localization/fonts/OPPOSerif.ttf"),
        ),
    ];
    for (label, bytes) in fonts {
        let from_ttf = yu_font::families_from_bytes(bytes);
        let source = FontSource::from_bytes(std::sync::Arc::new(bytes.to_vec()), FaceOrigin::Embedded).unwrap();
        let info = source.face_info(yu_font::FaceId(0)).unwrap();
        let from_db = info.families;
        assert!(!from_ttf.is_empty(), "{label} should have family names");
        assert_eq!(
            from_ttf.first(),
            from_db.first(),
            "{label} primary family must match fontdb"
        );
        assert!(
            from_ttf.iter().all(|f| from_db.contains(f)),
            "{label} families subset: {from_ttf:?} vs {from_db:?}"
        );
    }
    assert!(yu_font::families_from_bytes(&[0u8; 16]).is_empty());
}
