use yu_diag::*;

fn sample() -> Diag {
    Diag::fatal(code::vfs::YPF_BAD_INDEX, Boundary::Data)
        .at_data(b"bn.ypf".as_slice(), 0x24)
        .with_detail("index does not close")
        .caused_by(
            Diag::recoverable(code::vfs::MISSING, Boundary::Data)
                .at_data(vec![0x83, 0x5c, 0xff], 7)
                .with_detail("entry not found"),
        )
}

#[test]
fn diag_json_roundtrip() {
    let diag = sample();
    let line = diag.to_json_line();
    let back = Diag::from_json_line(&line).unwrap();
    assert_eq!(diag, back);
    assert_eq!(line, back.to_json_line());
}

#[test]
fn diag_json_script_loc_roundtrip() {
    let diag = Diag::unimplemented("rt.cmd.unknown", Boundary::Script).at(Loc::script(
        "ysbin/yst00001.ybn",
        Some("start".to_string()),
        42,
        Some("WAIT".to_string()),
    ));
    let back = Diag::from_json_line(&diag.to_json_line()).unwrap();
    assert_eq!(diag, back);
}

#[test]
fn display_keeps_causal_chain() {
    let text = sample().to_string();
    assert!(text.contains("vfs.ypf.bad_index"));
    assert!(text.contains("caused by"));
    assert!(text.contains("vfs.missing"));
}

#[test]
fn all_codes_are_registered() {
    for c in code::ALL_CODES {
        assert!(code::is_registered(c), "unregistered: {c}");
    }
}

#[test]
fn rejects_malformed_json() {
    assert!(Diag::from_json_line("{\"code\":\"x\"}").is_err());
    assert!(Diag::from_json_line("not json").is_err());
}

#[test]
fn malformed_unicode_escapes_never_panic() {
    let cases = [
        r#"{"code":"x","severity":"Fatal","boundary":"Data","where":{"kind":"none"},"detail":"\u中文","causes":[]}"#,
        r#"{"code":"x","severity":"Fatal","boundary":"Data","where":{"kind":"none"},"detail":"\uéX","causes":[]}"#,
        r#"{"code":"x","severity":"Fatal","boundary":"Data","where":{"kind":"none"},"detail":"\ud800x","causes":[]}"#,
        r#"{"code":"x","severity":"Fatal","boundary":"Data","where":{"kind":"none"},"detail":"\udc00","causes":[]}"#,
    ];
    for c in cases {
        assert!(Diag::from_json_line(c).is_err(), "expected Err for {c}");
    }
}

#[test]
fn non_ascii_detail_and_data_path_roundtrip() {
    let diag = Diag::recoverable("test.path", yu_diag::Boundary::Data)
        .at_data(vec![0x00, 0x1f, b'"', b'\\', 0x7f, 0x80, 0xe9, 0xff], 42)
        .with_detail("路径 テスト \"quoted\"\n\u{8}\u{c}\u{7f}");
    let line = diag.to_json_line();
    let back = Diag::from_json_line(&line).unwrap();
    assert_eq!(diag, back);
    assert_eq!(line, back.to_json_line());
}
