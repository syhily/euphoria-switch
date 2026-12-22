use yu_format::Codec;
use yu_format::script::scenario::LineState;
use yu_format::script::scenario::Replacement;
use yu_format::script::scenario::RewriteError;
use yu_format::script::scenario::UnitKind;
use yu_format::script::scenario::rewrite_line;
use yu_format::script::scenario::scan_units;

#[test]
fn scans_dialogue_macro_and_comment() {
    let mut state = LineState::default();
    let line = b"\\LC(\"\x82\xa0\")//comment\r";
    let units = scan_units(Codec::Cp932, line, &mut state);
    assert_eq!(units.len(), 1);
    assert_eq!(units[0].kind, UnitKind::Macro);
    assert_eq!(units[0].name, b"LC");
    assert_eq!(&line[units[0].text_start..units[0].text_end], b"\x82\xa0");
}

#[test]
fn scans_bare_text_and_strips_comment() {
    let mut state = LineState::default();
    let line = b"  \x96\x7b\x95\xb6  // tail\r";
    let units = scan_units(Codec::Cp932, line, &mut state);
    assert_eq!(units.len(), 1);
    assert_eq!(units[0].kind, UnitKind::Text);
    assert_eq!(&line[units[0].text_start..units[0].text_end], b"\x96\x7b\x95\xb6");
}

#[test]
fn scans_inline_text_after_command_chain() {
    let mut state = LineState::default();
    let line = b"\\VO(x)\\T(y)\x81\x79name\x81\x7a\r";
    let units = scan_units(Codec::Cp932, line, &mut state);
    assert_eq!(units.len(), 1);
    assert_eq!(units[0].kind, UnitKind::Text);
    assert_eq!(units[0].name, b"");
    assert_eq!(&line[units[0].text_start..units[0].text_end], b"\x81\x79name\x81\x7a");
}

#[test]
fn scans_multiple_dialogue_macros_in_order() {
    let mut state = LineState::default();
    let line = b"\\LC(\"a\")\\LC(\"b\")";
    let units = scan_units(Codec::Cp932, line, &mut state);
    assert_eq!(units.len(), 2);
    assert_eq!(units[0].seq, 0);
    assert_eq!(units[1].seq, 1);
}

#[test]
fn gbk_trail_backslash_is_not_syntax() {
    let mut state = LineState::default();
    let line = b"\x81\x5c\r";
    let units = scan_units(Codec::Gbk, line, &mut state);
    assert_eq!(units.len(), 1);
    assert_eq!(&line[units[0].text_start..units[0].text_end], b"\x81\x5c");
}

#[test]
fn block_comment_spans_lines() {
    let mut state = LineState::default();
    assert_eq!(
        scan_units(Codec::Cp932, b"/* open", &mut state),
        [] as [yu_format::script::scenario::UnitSpan; 0]
    );
    assert!(state.in_block_comment);
    assert_eq!(
        scan_units(Codec::Cp932, b"still", &mut state),
        [] as [yu_format::script::scenario::UnitSpan; 0]
    );
    assert_eq!(
        scan_units(Codec::Cp932, b"close */", &mut state),
        [] as [yu_format::script::scenario::UnitSpan; 0]
    );
    assert!(!state.in_block_comment);
    assert_eq!(scan_units(Codec::Cp932, b"text", &mut state).len(), 1);
}

#[test]
fn tunnel_quote_trail_does_not_close_string() {
    let mut state = LineState::default();
    let line = b"\\LC(\"\x81\x22x\")\r";
    let units = scan_units(Codec::Cp932, line, &mut state);
    assert_eq!(units.len(), 1);
    assert_eq!(&line[units[0].text_start..units[0].text_end], b"\x81\x22x");
    let out = rewrite_line(
        Codec::Cp932,
        line,
        &mut LineState::default(),
        &[Replacement {
            seq: 0,
            kind: UnitKind::Macro,
            name: b"LC",
            bytes: b"\x81\x5cy",
        }],
    )
    .unwrap();

    assert_eq!(out, b"\\LC(\"\x81\x5cy\")\r");
}

#[test]
fn rewrite_macro_and_text() {
    let mut state = LineState::default();
    let line = b"\\LC(\"a\")\r";
    let out = rewrite_line(
        Codec::Cp932,
        line,
        &mut state,
        &[Replacement {
            seq: 0,
            kind: UnitKind::Macro,
            name: b"LC",
            bytes: b"b",
        }],
    )
    .unwrap();
    assert_eq!(out, b"\\LC(\"b\")\r");

    let mut state = LineState::default();
    let line = b"\\VO(x)hello\r";
    let out = rewrite_line(
        Codec::Cp932,
        line,
        &mut state,
        &[Replacement {
            seq: 0,
            kind: UnitKind::Text,
            name: b"",
            bytes: b"world",
        }],
    )
    .unwrap();
    assert_eq!(out, b"\\VO(x)world\r");
}

#[test]
fn rewrite_rejects_bare_text_with_comment_syntax() {
    let mut state = LineState::default();
    let err = rewrite_line(
        Codec::Cp932,
        b"hello\r",
        &mut state,
        &[Replacement {
            seq: 0,
            kind: UnitKind::Text,
            name: b"",
            bytes: b"a//b",
        }],
    )
    .unwrap_err();
    assert_eq!(err, RewriteError::Syntax { seq: 0 });
}

#[test]
fn rewrite_fails_when_span_missing() {
    let mut state = LineState::default();
    let err = rewrite_line(
        Codec::Cp932,
        b"\\LC(\"a\")",
        &mut state,
        &[Replacement {
            seq: 3,
            kind: UnitKind::Macro,
            name: b"LC",
            bytes: b"b",
        }],
    )
    .unwrap_err();
    assert_eq!(err, RewriteError::MissingSpan { seq: 3 });
}
