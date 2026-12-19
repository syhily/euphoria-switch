use yu_model::tables::ScriptFile;
use yu_model::tables::decode_str_init;
use yu_test_support::evidence;

#[test]
fn script_file_projection_roundtrip() {
    let mut payload = vec![b'M'];
    payload.extend_from_slice(&7u16.to_le_bytes());
    payload.extend_from_slice(b"\"x\"");
    let mut windows = Vec::new();
    windows.extend_from_slice(&[43u8, 0]);

    windows.extend_from_slice(&1u16.to_le_bytes());

    windows.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    windows.extend_from_slice(&0u32.to_le_bytes());
    let mut inst = vec![43u8, 1, 0, 0];
    inst.extend_from_slice(&(windows.len() as u32).to_le_bytes());
    let mut data = Vec::new();
    data.extend_from_slice(b"YSTB");
    data.extend_from_slice(&495u32.to_le_bytes());
    data.extend_from_slice(&1u32.to_le_bytes());
    data.extend_from_slice(&(inst.len() as u32).to_le_bytes());
    data.extend_from_slice(&(windows.len() as u32).to_le_bytes());
    data.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    data.extend_from_slice(&4u32.to_le_bytes());
    data.extend_from_slice(&0u32.to_le_bytes());
    let k = [0x11u8, 0x22, 0x33, 0x44];
    let xor = |d: &[u8]| d.iter().enumerate().map(|(i, b)| b ^ k[i % 4]).collect::<Vec<u8>>();
    let line_no = 9u32.to_le_bytes();
    data.extend_from_slice(&xor(&inst));
    data.extend_from_slice(&xor(&windows));
    data.extend_from_slice(&xor(&payload));
    data.extend_from_slice(&xor(line_no.as_slice()));
    let sf = ScriptFile::parse(7, &data, k).expect("the synthetic YSTB projection");
    assert_eq!(sf.version, 495);
    assert_eq!(sf.group_count(), 1);
    assert_eq!(sf.group(0).unwrap().opcode, 43);
    assert_eq!(sf.windows.len(), 1);
    let w = sf.group_windows(0)[0];
    assert_eq!((w.kind, w.slot, w.length), (43, 1, payload.len() as u32));
    assert_eq!(sf.window_payload(&w), Some(payload.as_slice()));
    assert_eq!(sf.part4(), line_no.as_slice());
    assert_eq!(sf.source_position(0), Some(9));
}

#[test]
fn ysvr_string_init_decodes_ystb_literal() {
    assert_eq!(decode_str_init(b"M\x10\x00\"SCENARIO_START\""), b"SCENARIO_START");
    assert_eq!(decode_str_init(b"M\x13\x00\"es.ScenarioScript\""), b"es.ScenarioScript");

    assert_eq!(decode_str_init(b"M\x02\x00\"\""), b"");
}

#[test]
fn ysvr_string_init_keeps_escapes() {
    assert_eq!(decode_str_init(b"M\x06\x00\"a\\nb\""), b"a\nb");
    assert_eq!(decode_str_init(b"M\x06\x00\"a\\\\b\""), b"a\\b");
}

#[test]
fn ysvr_string_init_non_literal_is_verbatim() {
    assert_eq!(decode_str_init(b"plain"), b"plain");
    assert_eq!(decode_str_init(b"M\x00\x00"), b"M\x00\x00");
}

#[test]
fn game_build_function_pairs_come_from_the_generator() {
    use yu_test_support::evidence::get;

    let evidence = evidence!("sdk_game_map_normalized.flat.tsv");
    let game = |sdk: &str| get(&evidence, &format!("{sdk}.game")).trim_matches('"');
    let identical = |sdk: &str| get(&evidence, &format!("{sdk}.identical")) == "true";
    for (sdk, expected) in [
        ("0x421911", "0x421ecd"),
        ("0x453650", "0x454f2c"),
        ("0x408320", "0x408670"),
        ("0x426c74", "0x426734"),
        ("0x457c44", "0x459df4"),
        ("0x429ecc", "0x429954"),
        ("0x422b61", "0x423145"),
        ("0x403254", "0x4032f8"),
        ("0x40d040", "0x40d390"),
        ("0x42041c", "0x420900"),
        ("0x426fd4", "0x426a20"),
        ("0x429f19", "0x4299a1"),
        ("0x42306c", "0x423650"),
        ("0x4374f8", "0x43700c"),
        ("0x41d890", "0x41dd74"),
        ("0x41d8c0", "0x41dda4"),
        ("0x404208", "0x4042b8"),
        ("0x440714", "0x4413f0"),
    ] {
        assert_eq!(game(sdk), expected, "{sdk}");
    }
    for (sdk, _) in [("0x421911", ()), ("0x408320", ()), ("0x40d040", ()), ("0x404208", ())] {
        assert!(identical(sdk), "{sdk} keeps its normalized shape");
    }
    for sdk in ["0x41cf04", "0x41cccc"] {
        assert_eq!(
            get(&evidence, &format!("{sdk}.paired_by")).trim_matches('"'),
            "order",
            "{sdk}"
        );
    }
    assert_eq!(game("0x41cf04"), "0x41d3dc");
    assert_eq!(game("0x41cdc4"), "0x41d290");
    assert_eq!(game("0x41cccc"), "0x41d18c");
    assert_eq!(game("0x41cb9c"), "0x41d054");
    assert_eq!(get(&evidence, "0x41d940.game"), "null");
}
