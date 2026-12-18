use yu_format::Codec;
use yu_vm::other::scenario::*;

fn cp932(line: &[u8]) -> Vec<Token> {
    tokenize(line, Codec::Cp932)
}

fn texts(tokens: &[Token]) -> Vec<&[u8]> {
    tokens.iter().map(|t| t.text.as_slice()).collect()
}

#[test]
fn legacy_word_and_quote_scans_keep_opaque_lead_pairs() {
    for codec in [Codec::Cp932, Codec::Gbk, Codec::Big5] {
        let word = tokenize(b"#a\x82,b\r", codec);
        assert_eq!(
            texts(&word),
            [b"#".as_slice(), b"a\x82,b", b"\r"],
            "{codec:?}"
        );
        let quote = tokenize(b"\"a\x82\"b\"\r", codec);
        assert_eq!(texts(&quote), [b"a\x82\"b".as_slice(), b"\r"], "{codec:?}");
        assert_eq!(quote[0].code, 0x1f);
    }
}

#[test]
fn legacy_block_comment_does_not_close_on_a_trail_star() {
    let mut state = LexState::default();
    let first = tokenize_stateful(b"/*\x82*/ hidden\r", Codec::Cp932, &mut state);
    assert_eq!(texts(&first), [b"\r".as_slice()]);
    assert!(
        state.block_comment,
        "the asterisk is an opaque trailing byte after the lead"
    );
    let second = tokenize_stateful(b"*/ visible\r", Codec::Cp932, &mut state);
    assert_eq!(texts(&second), [b"visible".as_slice(), b"\r"]);
    assert!(!state.block_comment);
}

#[test]
fn utf8_words_quotes_and_comments_keep_character_boundaries() {
    let tokens = tokenize("#é終😀\r\"é終😀\"/*é終😀*/ok\r".as_bytes(), Codec::Utf8);
    assert_eq!(
        texts(&tokens),
        [
            b"#".as_slice(),
            "é終😀".as_bytes(),
            b"\r",
            "é終😀".as_bytes(),
            b"ok",
            b"\r",
        ]
    );
    assert_eq!(
        tokens.iter().map(|token| token.code).collect::<Vec<_>>(),
        [0x39, 0x20, 0, 0x1f, 0x20, 0]
    );
}

#[test]
fn label_line_splits_hash_and_identifier() {
    let t = cp932(b"#SCENARIO_START_RELEASE\r");
    assert_eq!(
        texts(&t),
        vec![b"#".as_slice(), b"SCENARIO_START_RELEASE", b"\r".as_slice()]
    );
    assert_eq!(t[0].code, 0x39);
    assert_eq!(t[1].code, 0x20);
    assert_eq!(t[2].code, EOL_CODE);
    assert_eq!(EOL_CODE, 0, "official CR token type code = 0");
}

#[test]
fn label_alias_hash_equals_is_one_token() {
    let t = cp932(b"#=saku02_01_14h_num007_rp0\r");
    assert_eq!(
        texts(&t),
        vec![
            b"#".as_slice(),
            b"saku02_01_14h_num007_rp0",
            b"\r".as_slice()
        ]
    );
    assert_eq!(t[0].code, 0x39, "`#=` still maps to `#`'s dedicated code");
    assert_eq!(t[1].code, 0x20, "label names are words (token 0x20)");
}

#[test]
fn macro_line_splits_punctuation_and_args() {
    let t = cp932(b"\\BGM(bgm05, 1000)\r");
    assert_eq!(
        texts(&t),
        vec![
            b"\\".as_slice(),
            b"BGM",
            b"(",
            b"bgm05",
            b",",
            b"1000",
            b")",
            b"\r"
        ]
    );
    assert_eq!(t[0].code, 0x33);
    assert_eq!(t[2].code, 0x34);
    assert_eq!(t[4].code, 0x36);
    assert_eq!(t[6].code, 0x35);
    assert_eq!(t[5].code, 0x20);
    assert_eq!(t[7].code, EOL_CODE);
}

#[test]
fn comment_line_is_only_eol_token() {
    let t = cp932(b"// this is a comment\r");
    assert_eq!(texts(&t), vec![b"\r".as_slice()]);
    assert_eq!(t[0].code, EOL_CODE);
}

#[test]
fn empty_line_has_no_tokens_blank_line_has_cr_token() {
    assert!(
        cp932(b"").is_empty(),
        "empty line = 0 tokens (official writes count 0 only)"
    );
    assert!(
        cp932(b" \t").is_empty(),
        "pure whitespace without CR = 0 tokens"
    );
    let t = cp932(b" \t\r\n");
    assert_eq!(texts(&t), vec![b"\r".as_slice()]);
    assert_eq!(t[0].code, EOL_CODE);
}

#[test]
fn string_literal_keeps_cp932_bytes_without_quotes() {
    let t = cp932(b"\\LC(\"\x82\xa0\")");
    assert_eq!(t[3].text, b"\x82\xa0".to_vec());
    assert_eq!(t[3].code, 0x1f, "official string token type code 0x1f");
    assert_eq!(t[4].code, 0x35);

    assert_eq!(t.len(), 5, "no trailing CR -> no EOL token appended");
}

#[test]
fn operator_pairs_use_dedicated_codes() {
    let t = cp932(b"++ += -= *= /=");
    let codes: Vec<i64> = t.iter().map(|x| x.code).collect();
    assert_eq!(codes, vec![0x0b, 0x0c, 0x0d, 0x0e, 0x0f]);
    let texts: Vec<&[u8]> = t.iter().map(|x| x.text.as_slice()).collect();
    assert_eq!(texts, vec![b"++".as_slice(), b"+=", b"-=", b"*=", b"/="]);
}

#[test]
fn unclassified_punctuation_is_code_0x10() {
    let t = cp932(b"=");
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].code, 0x10);
    assert_eq!(t[0].text, b"=".to_vec());
}

#[test]
fn semicolon_is_skipped() {
    let t = cp932(b"a ; b");
    assert_eq!(texts(&t), vec![b"a".as_slice(), b"b"]);
}

#[test]
fn same_line_block_comment_is_skipped() {
    let t = cp932(b"\\LC(/*x*/a)");
    assert_eq!(texts(&t), vec![b"\\".as_slice(), b"LC", b"(", b"a", b")"]);
}

#[test]
fn block_comment_state_survives_lines() {
    let mut state = LexState::default();
    let first = tokenize_stateful(b"a /* start\r", Codec::Cp932, &mut state);
    assert_eq!(texts(&first), vec![b"a".as_slice(), b"\r".as_slice()]);
    assert!(
        state.block_comment,
        "unclosed on this line; the state carries over"
    );

    let second = tokenize_stateful(b"still comment */ b\r", Codec::Cp932, &mut state);
    assert_eq!(texts(&second), vec![b"b".as_slice(), b"\r".as_slice()]);
    assert!(!state.block_comment, "back to normal lexing after `*/`");
}

#[test]
fn leading_minus_is_a_word() {
    for line in [b"-".as_slice(), b"-5", b"-abc"] {
        let t = cp932(line);
        assert_eq!(t.len(), 1, "{line:?}");
        assert_eq!(t[0].code, 0x20, "{line:?}");
        assert_eq!(t[0].text, line.to_vec());
    }
    let t = cp932(b"a-b");
    assert_eq!(texts(&t), vec![b"a".as_slice(), b"-b"]);
    assert_eq!(t[1].code, 0x20);
}

#[test]
fn slash_inside_word_stays_in_word() {
    let t = cp932(b"scenario/foo");
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].code, 0x20);
    assert_eq!(t[0].text, b"scenario/foo".to_vec());
}

#[test]
fn long_line_is_not_silently_truncated() {
    let mut line = Vec::new();
    for _ in 0..2000 {
        line.extend_from_slice(b"a ");
    }
    let t = cp932(&line);
    assert_eq!(t.len(), 2000);
}

#[test]
fn lead_bytes_follow_active_codec() {
    let gbk = tokenize(b"\xB0\xA1\r", Codec::Gbk);

    assert_eq!(gbk[0].text, b"\xB0\xA1");
    assert_eq!(gbk[0].code, 0x20);
    let big5 = tokenize(b"\xA4\x40\r", Codec::Big5);

    assert_eq!(big5[0].text, b"\xA4\x40");
    assert_eq!(big5[0].code, 0x20);
    let cp932 = tokenize(b"\x82\xa0\r", Codec::Cp932);

    assert_eq!(cp932[0].text, b"\x82\xa0");
    assert_eq!(cp932[0].code, 0x20);
}

#[test]
fn digit_leading_label_is_one_word() {
    let t = cp932(b"#03_01_22h\r");
    assert_eq!(texts(&t), vec![b"#".as_slice(), b"03_01_22h", b"\r"]);
    assert_eq!(t[1].code, 0x20);
    assert_eq!(t[2].code, EOL_CODE);

    let t = cp932(b"\\DrawCG(03_kur001_f,bg)");
    assert_eq!(t[3].text, b"03_kur001_f".to_vec());
    assert_eq!(t[3].code, 0x20);
}
