use yu_devtools::export::RubyMarkers;
use yu_devtools::export::TextCodecChoice;
use yu_devtools::export::TextProfile;
use yu_devtools::export::clean_line;
use yu_devtools::export::extract_macros;
use yu_devtools::export::group_arg_literals;
use yu_devtools::export::quoted_segments;
use yu_devtools::export::split_leading_command;
use yu_devtools::export::text_quoted_segments;
use yu_format::json;

#[test]
fn scenario_macro_extracts_quotes_and_escapes() {
    let line = "\\LC(\"a\\\"b\") \\VO(x) // tail";
    let macros = extract_macros(line);
    assert_eq!(macros, vec![("LC".to_string(), "a\"b".to_string())]);
}

#[test]
fn scenario_block_comment_skips_lines() {
    let mut in_block = false;
    assert_eq!(clean_line("/* \\LC(\"x\")", &mut in_block), "");
    assert_eq!(clean_line("\\LC(\"y\") */", &mut in_block), "");
    assert_eq!(clean_line("\\LC(\"z\")", &mut in_block), "\\LC(\"z\")");
}

#[test]
fn scenario_splits_bare_and_inline_text() {
    let (command, text) = split_leading_command(r"\VO(x)【名】「…」");
    assert_eq!(command.as_deref(), Some("VO"));
    assert_eq!(text.as_deref(), Some("【名】「…」"));
    let (command, text) = split_leading_command(r"\BGM(x)");
    assert_eq!(command.as_deref(), Some("BGM"));
    assert_eq!(text, None);
    let (command, text) = split_leading_command("bare text line");
    assert_eq!(command, None);
    assert_eq!(text.as_deref(), Some("bare text line"));
}

#[test]
fn literal_payload_splits_adjacent_quotes() {
    let payload = vec![b'M', 6, 0x00, 0x22, b'a', 0x22, 0x22, b'b', 0x22];
    let segments = quoted_segments(yu_format::Codec::Cp932, &payload);
    assert_eq!(segments, vec![&b"a"[..], &b"b"[..]]);
}

#[test]
fn literal_payload_supports_backtick_and_single_quote() {
    let payload = vec![b'M', 0x06, 0x00, 0x60, b'a', 0x60, 0x27, b'b', 0x27];
    let segments = quoted_segments(yu_format::Codec::Cp932, &payload);
    assert_eq!(segments, vec![&b"a"[..], &b"b"[..]]);
}

#[test]
fn gosub_arg_literals_keep_positions_for_empty_and_dynamic_params() {
    let mut args = Vec::new();
    let mut push = |text: &str| -> (u32, u32) {
        let encoded = yu_format::Codec::Cp932.encode_lossy(text);
        let mut quoted = vec![b'"'];
        quoted.extend_from_slice(&encoded);
        quoted.push(b'"');
        let mut payload = vec![b'M'];
        payload.extend(u16::try_from(quoted.len()).unwrap().to_le_bytes());
        payload.extend_from_slice(&quoted);
        let offset = u32::try_from(args.len()).unwrap();
        let len = u32::try_from(payload.len()).unwrap();
        args.extend_from_slice(&payload);
        (len, offset)
    };
    let window = |len: u32, offset: u32| {
        let mut bytes = [0u8; 12];
        bytes[0..2].copy_from_slice(&1u16.to_le_bytes());
        bytes[4..8].copy_from_slice(&len.to_le_bytes());
        bytes[8..12].copy_from_slice(&offset.to_le_bytes());
        yu_format::script::ystb::Window { bytes }
    };

    let (label_len, label_off) = push("es.CHAR.NAME");
    let (display_len, display_off) = push("【優理】");
    let (name_len, name_off) = push("");
    let (cg_len, cg_off) = push("c01");
    let dynamic_off = u32::try_from(args.len()).unwrap();
    args.extend_from_slice(b"H\0\0\0");
    let group = yu_format::script::ystb::Group {
        command: "GOSUB".into(),
        windows: vec![
            window(label_len, label_off),
            window(display_len, display_off),
            window(name_len, name_off),
            window(cg_len, cg_off),
            window(0, 0),
            window(4, dynamic_off),
        ],
    };
    let params = group_arg_literals(&group, &args, yu_format::Codec::Cp932, None);
    assert_eq!(
        params,
        vec![
            Some("【優理】".to_string()),
            Some(String::new()),
            Some("c01".to_string()),
            None
        ]
    );
}

#[test]
fn text_quoted_segments_reads_script_quote_styles() {
    let line = br#"\CHAR.NAME("A", 'B', `C`) // D"#;
    assert_eq!(text_quoted_segments(line), vec![&b"A"[..], &b"B"[..], &b"C"[..]]);
}

#[test]
fn text_profile_parses_mixed_codecs_and_markers() {
    let raw = r#"{
            "adapter": "eris",
            "codec": "gbk",
            "script_codec": "cp932",
            "char_def": "script/UserDefine/キャラ名定義.txt",
            "text_define": "script/UserDefine/メイン定義.txt",
            "name_api": "es.CHAR.NAME",
            "mark_api": "es.CHAR.NAME.MARK.SET",
            "arg_mapping": { "match": 0, "name": 1, "cg": 2 },
            "marks": ["「", "『", "（"],
            "two_part": { "separator": "／", "enabled": true },
            "ruby": { "open": "≪", "mid": "／", "close": "≫" }
        }"#;
    let value = json::parse(raw).unwrap();
    let profile = TextProfile::from_json(&value).unwrap();
    assert_eq!(profile.adapter.as_deref(), Some("eris"));
    assert_eq!(profile.codec, Some(yu_format::Codec::Gbk));
    assert_eq!(profile.script_codec, Some(yu_format::Codec::Cp932));
    assert_eq!(profile.name_api.as_deref(), Some("es.CHAR.NAME"));
    assert_eq!(profile.mark_api.as_deref(), Some("es.CHAR.NAME.MARK.SET"));
    assert_eq!(profile.match_arg, Some(0));
    assert_eq!(profile.name_arg, Some(1));
    assert_eq!(profile.marks, vec!["「", "『", "（"]);
    assert_eq!(profile.two_part_separator.as_deref(), Some("／"));
    assert_eq!(
        profile.ruby,
        Some(RubyMarkers {
            open: "≪".into(),
            mid: "／".into(),
            close: "≫".into(),
        })
    );
}

#[test]
fn text_profile_rejects_invalid_codec() {
    let value = json::parse(r#"{"script_codec":"unknown"}"#).unwrap();
    assert!(TextProfile::from_json(&value).is_err());
}

#[test]
fn text_codec_choice_parses() {
    assert_eq!(
        TextCodecChoice::parse("gbk").unwrap(),
        TextCodecChoice::Fixed(yu_format::Codec::Gbk)
    );

    assert_eq!(
        TextCodecChoice::parse("utf8").unwrap(),
        TextCodecChoice::Fixed(yu_format::Codec::Utf8)
    );
}
