use yu_engine::engine::CompatMode;
use yu_engine::engine::EngineOptions;
use yu_engine::engine::FontChoice;
use yu_engine::engine::apply_patch_font;
use yu_vfs::ChecksumPolicy;

#[test]
fn real_patch_font_is_detected_and_forced() {
    let root = std::env::temp_dir().join(format!("yu-patch-font-engine-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("hook.ini"), b"[FONT]\nFONTFILENAME=patch.ttf\n").unwrap();
    std::fs::write(
        root.join("patch.ttf"),
        yu_test_support::repo_bytes!("/localization/fonts/MiSans.ttf"),
    )
    .unwrap();
    let font = yu_engine::patch::detect_patch_font_in(&root)
        .unwrap()
        .expect("the patch font should be detected");
    let actual = yu_font::families_from_bytes(&font.load().unwrap())
        .into_iter()
        .next()
        .expect("the font should have a family");

    let mut opts = EngineOptions::default();
    apply_patch_font(&mut opts, &font).unwrap();
    assert!(
        opts.font_lock,
        "patch fonts must be forced, or text named by scripts renders with the wrong glyphs"
    );
    assert_eq!(opts.font_bytes.len(), 1);
    assert!(matches!(opts.font, FontChoice::HostFont(0)));

    let mut opts = EngineOptions {
        font: FontChoice::Family(actual),
        ..EngineOptions::default()
    };
    apply_patch_font(&mut opts, &font).unwrap();
    assert!(
        opts.font_lock,
        "a host choice of the same family must also be promoted to forced"
    );
    assert_eq!(
        opts.font_bytes.len(),
        1,
        "a name without bytes must be injected on demand"
    );

    let mut opts = EngineOptions {
        font: FontChoice::Family("MS Gothic".to_string()),
        ..EngineOptions::default()
    };
    apply_patch_font(&mut opts, &font).unwrap();
    assert!(opts.font_lock, "an unlocked host font cannot decode the carrier glyphs");
    assert_eq!(opts.font_bytes.len(), 1);

    let mut opts = EngineOptions {
        font: FontChoice::Family("MS Gothic".to_string()),
        font_lock: true,
        ..EngineOptions::default()
    };
    apply_patch_font(&mut opts, &font).unwrap();
    assert!(opts.font_lock);
    assert!(opts.font_bytes.is_empty(), "an explicitly locked host font wins");

    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn compat_mode_parse_and_policy_mapping() {
    assert_eq!(CompatMode::default(), CompatMode::Auto);
    assert!(CompatMode::parse("AUDO").is_err());
    for value in ["auto", " Auto ", "strict", "LOOSE"] {
        assert!(CompatMode::parse(value).is_ok(), "{value}");
    }
    assert!(CompatMode::parse("relaxed").is_err());
    assert_eq!(CompatMode::parse("strict").unwrap(), CompatMode::Strict);
    assert_eq!(CompatMode::parse("loose").unwrap(), CompatMode::Loose);

    assert_eq!(CompatMode::Auto.checksum_policy(), ChecksumPolicy::Strict);
    assert_eq!(CompatMode::Loose.checksum_policy(), ChecksumPolicy::Loose);
    assert_eq!(CompatMode::Strict.checksum_policy(), ChecksumPolicy::Strict);
}
