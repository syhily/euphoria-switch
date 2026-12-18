use std::path::{Path, PathBuf};
use yu_engine::patch::*;
use yu_engine::project::Project;
use yu_format::Codec;

fn temp_root(tag: &str) -> PathBuf {
    let base = std::env::var_os("YURIS_TEST_TMP")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp"));
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = base.join(format!(
        "yu-patch-static-{tag}-{}-{unique}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn synthetic_555(tag: &str, exes: &[(&str, Codec, usize)]) -> (Project, PathBuf) {
    let root = temp_root(tag);
    let data = root.join("data");
    std::fs::create_dir_all(data.join("ysbin")).unwrap();
    let mut header = b"YSCM".to_vec();
    header.extend_from_slice(&555u32.to_le_bytes());
    std::fs::write(data.join("ysbin/ysc.ybn"), header).unwrap();
    for (name, codec, padding) in exes {
        let mut bytes = vec![0u8; *padding];
        bytes.extend_from_slice(&lead_table(*codec));
        std::fs::write(root.join(name), bytes).unwrap();
    }
    let project = Project::discover(&root, None).unwrap();
    (project, root)
}

#[test]
fn helper_exe_names_are_classified() {
    for name in [
        "游戏设置.exe",
        "settings.exe",
        "Settings.exe",
        "inst.exe",
        "install.exe",
        "ysicon.exe",
        "エンジン設定.exe",
    ] {
        assert!(
            is_helper_exe(Path::new(name)),
            "{name} should be classified as a helper"
        );
    }
    for name in [
        "MainGame.exe",
        "Sample5.exe",
        "ゲーム本体.exe",
        "sample.exe",
    ] {
        assert!(!is_helper_exe(Path::new(name)), "{name} is not a helper");
    }
}

#[test]
fn helper_exe_encoding_does_not_poison_or_override_main_exe() {
    let (project, root) = synthetic_555(
        "helper",
        &[
            ("MainGame.exe", Codec::Cp932, 1024),
            ("游戏设置.exe", Codec::Gbk, 0),
        ],
    );
    let (codec, evidence) = static_codec_for_v555(&project).expect("the main-exe static table");
    assert_eq!(codec, Codec::Cp932);
    assert!(evidence.contains("MainGame.exe"), "{evidence}");
    assert!(!evidence.contains("游戏设置.exe"), "{evidence}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn main_exe_conflict_is_none() {
    let (project, root) = synthetic_555(
        "conflict",
        &[
            ("main_a.exe", Codec::Cp932, 1024),
            ("main_b.exe", Codec::Gbk, 512),
        ],
    );
    assert_eq!(
        static_codec_for_v555(&project),
        None,
        "main-exe codec conflict; no guessing"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn literal_scores_pick_the_table_that_closes_gbk_text() {
    let pc3 = b"\x22\xd1\xe0\x22";

    let mut gbk = LiteralScore::default();
    gbk.score_literal(pc3, Codec::Gbk);
    assert_eq!((gbk.closed, gbk.unterminated, gbk.score), (1, 0, 0));
    let mut cp932 = LiteralScore::default();
    cp932.score_literal(pc3, Codec::Cp932);
    assert_eq!((cp932.closed, cp932.unterminated), (0, 1));

    let long = b"\x22\xa1\xbe\xb9\xb2\xcd\xa8\xa1\xbf\xcc\xec\xca\xb9\
                     \xb3\xc1\xc3\xdf\xb5\xc4\xd0\xa1\xd5\xf2\xa1\xaa\xc3\xd7\
                     \xb5\xc2\xb1\xb4\xb6\xfb\x22";
    let mut gbk = LiteralScore::default();
    gbk.score_literal(long, Codec::Gbk);
    let mut cp932 = LiteralScore::default();
    cp932.score_literal(long, Codec::Cp932);
    assert_eq!(gbk.score, 0, "GBK should close");
    assert!(cp932.score >= 8, "CP932 should not close: {}", cp932.score);
}

#[test]
fn patch_kind_parses_all_routes_and_aliases() {
    for (value, kind) in [
        ("auto", PatchKind::Auto),
        ("original", PatchKind::Original),
        ("cp932", PatchKind::Original),
        ("gbk", PatchKind::Gbk),
        ("big5", PatchKind::Big5),
        ("cp950", PatchKind::Big5),
        ("cp949", PatchKind::Cp949),
        ("uhc", PatchKind::Cp949),
        ("euc-kr", PatchKind::Cp949),
        ("kr", PatchKind::Cp949),
        ("cp1252", PatchKind::Cp1252),
        ("windows-1252", PatchKind::Cp1252),
        ("es", PatchKind::Cp1252),
        ("spanish", PatchKind::Cp1252),
        ("utf8", PatchKind::Utf8),
        ("utf-8", PatchKind::Utf8),
        ("tunnel", PatchKind::Tunnel),
    ] {
        assert_eq!(PatchKind::parse(value).unwrap(), kind, "{value}");
    }
    assert!(PatchKind::parse("euc-jp").is_err());
}

#[test]
fn script_names_map_to_script_ids() {
    assert_eq!(script_id_of_name(b"yst00273.ybn"), Some(273));
    assert_eq!(script_id_of_name(b"yst00000.ybn"), Some(0));
    assert_eq!(script_id_of_name(b"ysc.ybn"), None);
    assert_eq!(script_id_of_name(b"yst273.ybn"), None);
    assert_eq!(script_id_of_name(b"yst00a73.ybn"), None);
}
