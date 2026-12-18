use yu_rt::scriptpos::*;

#[test]
fn zero_stack_layout_matches_engine() {
    let sp = ScriptPos::default();
    let blob = sp.encode().expect("encode");
    let mut expect = MAGIC.to_vec();

    expect.extend_from_slice(b"aaaaaa");

    expect.extend(std::iter::repeat_n(b'a', 24));
    assert_eq!(blob, expect);
    assert_eq!(ScriptPos::decode(&blob).unwrap(), sp);
}

#[test]
fn nibble_order_and_frame_layout_match_engine() {
    let sp = ScriptPos {
        if_entries: vec![IfEntry {
            loop_depth: 0,
            entry_pc: 0x0a,
            end_pc: 0x0b,
        }],
        ..Default::default()
    };
    let blob = sp.encode().expect("encode");
    let mut expect = MAGIC.to_vec();

    expect.extend_from_slice(b"ab");

    expect.extend_from_slice(b"aaaaaaaaak");
    expect.extend_from_slice(b"aaaaaaal");

    expect.extend_from_slice(b"aaaa");

    expect.extend(std::iter::repeat_n(b'a', 24));

    assert_eq!(blob, expect);
    assert_eq!(ScriptPos::decode(&blob).unwrap(), sp);
}

#[test]
fn roundtrip_preserves_all_fields() {
    let sp = ScriptPos {
        if_entries: vec![
            IfEntry {
                loop_depth: 2,
                entry_pc: 0x1234_5678,
                end_pc: 0x9abc_def0,
            },
            IfEntry {
                loop_depth: 0,
                entry_pc: 0xffff_ffff,
                end_pc: 0,
            },
        ],
        gosub_entries: vec![GosubEntry {
            if_depth: 1,
            loop_depth: 3,
            return_pc: 0x0bad_f00d,
            return_script: 0x1234,
        }],
        loop_entries: vec![LoopEntry {
            if_depth: 1,
            body_pc: 0x1111_1111,
            end_pc: 0x2222_2222,
            counter: 5,
            limit: -1,
        }],
        text_line: 0x7fff_ffff,
        pc: 0x8000_0000,
        script_name: b"data\\script\\eris\\stdlib\\ystdlib.yst".to_vec(),
        tail_byte: 0,
    };
    let blob = sp.encode().expect("encode");
    assert_eq!(
        blob.len(),
        8 + 2 + 2 * 18 + 2 + 20 + 2 + 34 + 8 + 8 + 8 + sp.script_name.len()
    );
    assert_eq!(ScriptPos::decode(&blob).unwrap(), sp);
}

#[test]
fn gosub_return_script_is_wire_u32_and_decode_keeps_low16() {
    let sp = ScriptPos {
        gosub_entries: vec![GosubEntry {
            if_depth: 1,
            loop_depth: 2,
            return_pc: 0x0c,
            return_script: 0xabcd,
        }],
        ..Default::default()
    };
    let blob = sp.encode().expect("encode");
    assert_eq!(blob.len(), 8 + 2 + 2 + 2 + 20 + 8 + 8 + 8);

    let rec = &blob[12..];
    assert_eq!(&rec[0..2], b"ab");

    assert_eq!(&rec[2..4], b"ac");

    assert_eq!(&rec[4..12], b"aaaaaaam");

    assert_eq!(&rec[12..20], b"aaaaklmn");

    let mut tampered = blob.clone();
    tampered[12 + 12..12 + 16].copy_from_slice(b"abab");
    assert_eq!(
        ScriptPos::decode(&tampered).unwrap().gosub_entries[0].return_script,
        0xabcd
    );
}

#[test]
fn decode_clamps_oversized_name_length_like_loader() {
    let sp = ScriptPos {
        script_name: vec![b'q'; MAX_SCRIPT_NAME],
        ..Default::default()
    };
    let mut blob = sp.encode().expect("encode");

    let over = (MAX_SCRIPT_NAME + 5) as u32;
    let mut name_len = Vec::new();
    push_u32(&mut name_len, over);
    blob[30..38].copy_from_slice(&name_len);
    let decoded = ScriptPos::decode(&blob).expect("decode");
    assert_eq!(decoded.script_name.len(), MAX_SCRIPT_NAME);
}

#[test]
fn decode_hand_built_engine_blob() {
    let mut blob = MAGIC.to_vec();
    blob.extend_from_slice(b"ab");

    blob.extend_from_slice(b"aa");

    blob.extend_from_slice(b"aaaaaaak");

    blob.extend_from_slice(b"aaaaaaal");

    blob.extend_from_slice(b"ab");

    blob.extend_from_slice(b"ab");

    blob.extend_from_slice(b"ac");

    blob.extend_from_slice(b"aaaaaaam");

    blob.extend_from_slice(b"aaaaaaad");

    blob.extend_from_slice(b"ab");

    blob.extend_from_slice(b"ab");

    blob.extend_from_slice(b"aaaaaaan");

    blob.extend_from_slice(b"aaaaaaao");

    blob.extend_from_slice(b"aaaaaaac");

    blob.extend_from_slice(b"aaaaaaaf");

    blob.extend_from_slice(b"aaaaaaah");

    blob.extend_from_slice(b"aaaaaabb");

    blob.extend_from_slice(b"aaaaaaab");

    blob.push(b'x');
    let sp = ScriptPos::decode(&blob).expect("decode");
    assert_eq!(
        sp.if_entries,
        vec![IfEntry {
            loop_depth: 0,
            entry_pc: 0x0a,
            end_pc: 0x0b
        }]
    );
    assert_eq!(
        sp.gosub_entries,
        vec![GosubEntry {
            if_depth: 1,
            loop_depth: 2,
            return_pc: 0x0c,
            return_script: 3
        }]
    );
    assert_eq!(
        sp.loop_entries,
        vec![LoopEntry {
            if_depth: 1,
            body_pc: 0x0d,
            end_pc: 0x0e,
            counter: 2,
            limit: 5
        }]
    );
    assert_eq!(sp.text_line, 7);
    assert_eq!(sp.pc, 0x11);
    assert_eq!(sp.script_name, b"x");
}

#[test]
fn decode_rejects_legacy_eight_byte_blob() {
    let legacy = [0u8, 1, 0, 0, 2, 0, 0, 0];
    let err = ScriptPos::decode(&legacy).unwrap_err();
    assert!(err.contains("legacy-kernel 8-byte"), "{err}");
}

#[test]
fn decode_rejects_bad_magic_and_truncation() {
    let mut blob = ScriptPos::default().encode().unwrap();
    blob[0] = 0;
    assert!(ScriptPos::decode(&blob).is_err());
    let full = ScriptPos::default().encode().unwrap();
    assert!(ScriptPos::decode(&full[..full.len() - 1]).is_err());
}

#[test]
fn decode_rejects_non_hex_chars_and_long_name() {
    let mut blob = ScriptPos::default().encode().unwrap();
    blob[8] = b'0';

    assert!(ScriptPos::decode(&blob).is_err());
    let sp = ScriptPos {
        script_name: vec![b'x'; MAX_SCRIPT_NAME + 1],
        ..Default::default()
    };
    assert!(sp.encode().is_err());
}

#[test]
fn official_0479_task_blob_roundtrips_byte_exact() {
    const BLOB: [u8; 82] = [
        0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61,
        0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x6d, 0x61, 0x61, 0x61, 0x61,
        0x61, 0x61, 0x65, 0x64, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x63, 0x69, 0x6b, 0x75, 0x72,
        0x6f, 0x32, 0x5c, 0x73, 0x63, 0x72, 0x69, 0x70, 0x74, 0x5c, 0x75, 0x73, 0x65, 0x72, 0x73,
        0x63, 0x72, 0x69, 0x70, 0x74, 0x5c, 0x6e, 0x65, 0x77, 0x5c, 0x30, 0x30, 0x5f, 0x6f, 0x70,
        0x30, 0x30, 0x31, 0x2e, 0x74, 0x78, 0x74,
    ];
    let (sp, wire) =
        ScriptPos::decode_for_wire(&BLOB, WIRE_GOSUB_U16).expect("official 0.479 task block");
    assert_eq!(wire.map(|w| w.gosub_count), Some(GosubCount::U16));
    assert!(sp.if_entries.is_empty());
    assert!(sp.gosub_entries.is_empty());
    assert!(sp.loop_entries.is_empty());
    assert_eq!(sp.tail_byte, 0);
    assert_eq!(sp.text_line, 12);
    assert_eq!(sp.pc, 67);
    assert_eq!(sp.script_name, br"kuro2\script\userscript\new\00_op001.txt");
    assert_eq!(sp.encode_with_wire(WIRE_GOSUB_U16).unwrap(), BLOB);
}

#[test]
fn official_0479_task_blob_with_gosub_frames_roundtrips() {
    const BLOB: [u8; 115] = [
        0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x61, 0x61, 0x61, 0x61, 0x61, 0x63, 0x61,
        0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x62, 0x6c, 0x61, 0x61, 0x61, 0x61,
        0x61, 0x61, 0x69, 0x66, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x62, 0x64, 0x70,
        0x70, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x62, 0x6c, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61,
        0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x62, 0x65, 0x6b, 0x61,
        0x61, 0x61, 0x61, 0x61, 0x61, 0x63, 0x62, 0x6b, 0x75, 0x72, 0x6f, 0x32, 0x5c, 0x73, 0x63,
        0x72, 0x69, 0x70, 0x74, 0x5c, 0x65, 0x72, 0x69, 0x73, 0x5c, 0x65, 0x73, 0x5f, 0x73, 0x63,
        0x65, 0x6e, 0x61, 0x72, 0x69, 0x6f, 0x2e, 0x79, 0x73, 0x74,
    ];
    let (sp, _) =
        ScriptPos::decode_for_wire(&BLOB, WIRE_GOSUB_U16).expect("official 0.479 task block");
    assert_eq!(sp.gosub_entries.len(), 2);
    assert_eq!(sp.pc, 330);
    assert_eq!(sp.script_name, br"kuro2\script\eris\es_scenario.yst");
    assert_eq!(sp.encode_with_wire(WIRE_GOSUB_U16).unwrap(), BLOB);
}

#[test]
fn wrong_wire_generation_is_rejected() {
    const BLOB: [u8; 115] = [
        0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x61, 0x61, 0x61, 0x61, 0x61, 0x63, 0x61,
        0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x62, 0x6c, 0x61, 0x61, 0x61, 0x61,
        0x61, 0x61, 0x69, 0x66, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x62, 0x64, 0x70,
        0x70, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x62, 0x6c, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61,
        0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x62, 0x65, 0x6b, 0x61,
        0x61, 0x61, 0x61, 0x61, 0x61, 0x63, 0x62, 0x6b, 0x75, 0x72, 0x6f, 0x32, 0x5c, 0x73, 0x63,
        0x72, 0x69, 0x70, 0x74, 0x5c, 0x65, 0x72, 0x69, 0x73, 0x5c, 0x65, 0x73, 0x5f, 0x73, 0x63,
        0x65, 0x6e, 0x61, 0x72, 0x69, 0x6f, 0x2e, 0x79, 0x73, 0x74,
    ];
    assert!(ScriptPos::decode_with(&BLOB, WIRE_GOSUB_U8).is_err());
}

#[test]
fn official_0495_task_blob_roundtrips_byte_exact() {
    const BLOB: [u8; 90] = [
        0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x61, 0x61, 0x61, 0x62, 0x61, 0x61, 0x61,
        0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x63, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61,
        0x69, 0x63, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61,
        0x61, 0x61, 0x62, 0x65, 0x6b, 0x61, 0x61, 0x61, 0x61, 0x61, 0x61, 0x63, 0x61, 0x64, 0x61,
        0x74, 0x61, 0x5c, 0x73, 0x63, 0x72, 0x69, 0x70, 0x74, 0x5c, 0x65, 0x72, 0x69, 0x73, 0x5c,
        0x65, 0x73, 0x5f, 0x73, 0x63, 0x65, 0x6e, 0x61, 0x72, 0x69, 0x6f, 0x2e, 0x79, 0x73, 0x74,
    ];
    let (sp, wire) =
        ScriptPos::decode_for_wire(&BLOB, WIRE_GOSUB_U8).expect("official 0.495 task block");
    assert_eq!(wire.map(|w| w.gosub_count), Some(GosubCount::U8));
    assert!(sp.if_entries.is_empty());
    assert_eq!(sp.gosub_entries.len(), 1);
    assert_eq!(sp.pc, 330);
    assert_eq!(sp.script_name, br"data\script\eris\es_scenario.yst");
    assert_eq!(sp.encode_with_wire(WIRE_GOSUB_U8).unwrap(), BLOB);
}
