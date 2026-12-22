use std::path::PathBuf;

use yu_engine::patch::detect_patch_font_in;
use yu_engine::patch::lead_table;
use yu_engine::patch::parse_hook_font;
use yu_engine::patch::static_codec_in_bytes;
use yu_format::Codec;

fn temp_root(tag: &str) -> PathBuf {
    let base = std::env::var_os("YURIS_TEST_TMP").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp"),
        PathBuf::from,
    );
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = base.join(format!("yu-patch-font-{tag}-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn sample_hook_ini() -> &'static [u8] {
    b"# \xe4\xb8\x8d\xe9\x9c\x80\xe8\xa6\x81\xe7\x9a\x84\xe9\x83\xa8\xe5\x88\x86\xe5\x8f\xaf\xe4\xbb\xa5\xe7\x9b\xb4\xe6\x8e\xa5\xe5\x88\xa0\xe6\x8e\x89\r\n\
          [GLOBAL]\r\nDEBUG=0\r\n\r\n\
          [FONT]\r\n\
          # \xe5\xad\x97\xe4\xbd\x93\xe5\x90\x8d\r\n\
          FONTNAME=qiandong\r\n\
          FONTFILENAME=qiandong.ttf\r\n\
          CHARSET=128\r\n\r\n\
          [WINDOW]\r\nENABLE=0\r\n"
}

#[test]
fn parses_font_section_case_insensitively() {
    let hook = parse_hook_font(sample_hook_ini());
    assert_eq!(hook.name.as_deref(), Some("qiandong"));
    assert_eq!(hook.file.as_deref(), Some("qiandong.ttf"));
}

#[test]
fn ignores_font_keys_outside_font_section() {
    let ini = b"[GLOBAL]\nFONTFILENAME=wrong.ttf\n[FONT]\nfontfilename=ok.ttf\n";
    let hook = parse_hook_font(ini);
    assert_eq!(hook.file.as_deref(), Some("ok.ttf"));
}

#[test]
fn strips_quotes_around_values() {
    let ini = b"[FONT]\nFONTNAME=\"qiandong\"\nFONTFILENAME='fonts\\\\qiandong.ttf'\n";
    let hook = parse_hook_font(ini);
    assert_eq!(hook.name.as_deref(), Some("qiandong"));
    assert_eq!(hook.file.as_deref(), Some("fonts\\\\qiandong.ttf"));
}

#[test]
fn no_hook_ini_means_no_font() {
    let root = temp_root("none");
    assert_eq!(detect_patch_font_in(&root).unwrap(), None);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn detects_font_next_to_hook_ini() {
    let root = temp_root("direct");
    std::fs::write(root.join("hook.ini"), sample_hook_ini()).unwrap();
    std::fs::write(root.join("qiandong.ttf"), b"not a real font").unwrap();
    let font = detect_patch_font_in(&root).unwrap().unwrap();
    assert_eq!(font.path, root.join("qiandong.ttf"));
    assert_eq!(font.declared_name.as_deref(), Some("qiandong"));
    assert!(font.source.contains("FONTFILENAME=qiandong.ttf"));
    assert_eq!(font.load().unwrap(), b"not a real font");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn detects_font_in_fonts_subdir_and_case_insensitive_hook_name() {
    let root = temp_root("subdir");
    std::fs::create_dir_all(root.join("fonts")).unwrap();
    std::fs::write(root.join("Hook.ini"), sample_hook_ini()).unwrap();
    std::fs::write(root.join("fonts/qiandong.ttf"), b"font").unwrap();
    let font = detect_patch_font_in(&root).unwrap().unwrap();
    assert_eq!(font.path, root.join("fonts/qiandong.ttf"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn detects_font_in_development_data_layout() {
    let root = temp_root("data-layout");
    std::fs::create_dir_all(root.join("data")).unwrap();
    std::fs::write(root.join("data/hook.ini"), sample_hook_ini()).unwrap();
    std::fs::write(root.join("data/qiandong.ttf"), b"font").unwrap();
    let font = detect_patch_font_in(&root).unwrap().unwrap();
    assert_eq!(font.path, root.join("data/qiandong.ttf"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn missing_declared_font_is_explicit_error() {
    let root = temp_root("missing");
    std::fs::write(root.join("hook.ini"), sample_hook_ini()).unwrap();
    let err = detect_patch_font_in(&root).unwrap_err().to_string();
    assert!(
        err.contains("qiandong.ttf"),
        "the error must mention the declared file name: {err}"
    );
    assert!(
        err.contains("file is missing"),
        "the error must say it was not found: {err}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn empty_font_file_is_explicit_error() {
    let root = temp_root("empty");
    std::fs::write(root.join("hook.ini"), sample_hook_ini()).unwrap();
    std::fs::write(root.join("qiandong.ttf"), b"").unwrap();
    let err = detect_patch_font_in(&root).unwrap_err().to_string();
    assert!(err.contains("empty file"), "{err}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn hook_without_font_section_is_not_a_font_patch() {
    let root = temp_root("nofont");
    std::fs::write(root.join("hook.ini"), b"[GLOBAL]\nDEBUG=0\n").unwrap();
    assert_eq!(detect_patch_font_in(&root).unwrap(), None);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn static_lead_table_detects_each_codec() {
    for codec in [Codec::Cp932, Codec::Gbk, Codec::Big5] {
        let mut bytes = vec![0xffu8; 37];
        bytes.extend_from_slice(&lead_table(codec));
        bytes.extend_from_slice(&[0xaau8; 19]);
        assert_eq!(
            static_codec_in_bytes(&bytes),
            Some(codec),
            "{} lead table",
            codec.as_str()
        );
    }
}

#[test]
fn static_lead_table_absent_or_ambiguous_is_none() {
    assert_eq!(static_codec_in_bytes(&[0u8; 512]), None);
    let mut both = Vec::new();
    both.extend_from_slice(&lead_table(Codec::Cp932));
    both.extend_from_slice(&lead_table(Codec::Gbk));
    assert_eq!(static_codec_in_bytes(&both), None, "both tables hit; no guessing");
}
