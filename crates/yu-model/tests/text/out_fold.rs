use yu_model::text::TextState;
use yu_test_support::evidence;

#[test]
fn text_out_fold_and_limits_match_0474_vectors() {
    use yu_format::Codec;
    use yu_model::value::Value;
    use yu_test_support::evidence::get;

    let evidence = evidence!("p0_dialog_underscore_vectors.flat.tsv");
    let hex_bytes = |path: &str| -> Vec<u8> {
        let text = get(&evidence, path).trim_matches('"');
        assert!(text.len() % 2 == 0);
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    };
    let input = hex_bytes("underscore_text_out.str_folding.in_hex");
    let output = hex_bytes("underscore_text_out.str_folding.out_hex");
    assert_eq!(input.len(), 7, "A, TAB, 0x7F, 0xB1, あ (CP932 pair), Z");
    assert_eq!(
        TextState::fold_text_out_bytes(Codec::Cp932, &input),
        output,
        "control bytes fold to space, lead pairs and 0x20/0x7E stay"
    );
    assert_eq!(
        get(&evidence, "underscore_text_out.str_folding.flags").trim_matches('"'),
        "111121"
    );
    let pitches: Vec<i64> = get(&evidence, "underscore_text_out.str_folding.pitches")
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(|v| v.trim().parse().unwrap())
        .collect();
    assert_eq!(pitches, vec![12, 12, 12, 12, 24, 12], "the CP932 pair advances 24");
    assert_eq!(
        Value::Int(-123456789012).cast_to_str().unwrap(),
        Value::Str(
            get(&evidence, "underscore_text_out.int_neg64.bytes")
                .trim_matches('"')
                .as_bytes()
                .to_vec()
        )
    );
    for key in ["float_3_5", "float_neg_0_125"] {
        let text = get(&evidence, &format!("underscore_text_out.{key}")).trim_matches('"');
        let value: f64 = text.parse().unwrap();
        assert_eq!(
            Value::Float(value).cast_to_str().unwrap(),
            Value::Str(text.as_bytes().to_vec()),
            "{key}"
        );
    }
    assert_eq!(get(&evidence, "underscore_text_out.len_0x400_ok"), "true");
    assert_eq!(
        get(&evidence, "underscore_text_out.len_0x401_err").trim(),
        "[\"0xffffffff\",\"0x18e8e\"]"
    );
    assert_eq!(get(&evidence, "underscore_text_out.total_0x1ffd_ok"), "true");
    assert_eq!(
        get(&evidence, "underscore_text_out.total_0x1ffe_err").trim(),
        "[\"0xffffffff\",\"0x18e70\"]"
    );
    assert_eq!(
        TextState::fold_text_out_bytes(Codec::Big5, &[0xa1, 0x41]),
        vec![0xa1, 0x41]
    );
}
