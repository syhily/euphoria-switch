#![allow(clippy::unwrap_used)]

use yu_format::script::scenario::UnitKind;
use yu_format::translation::ScenarioUnit;
use yu_format::translation::TranslationTable;
use yu_format::translation::normalize_scenario_path;

#[test]
fn normalizes_scenario_paths() {
    assert_eq!(normalize_scenario_path("scenario\\Foo.TXT"), "scenario/foo.txt");
    assert_eq!(normalize_scenario_path("./scenario/foo.txt"), "scenario/foo.txt");
    assert_eq!(normalize_scenario_path("/scenario/foo.txt"), "scenario/foo.txt");
}

#[test]
fn word_lookup_counts_hits_and_misses() {
    let mut table = TranslationTable::default();
    table.insert_word(3, 9, b"ok".to_vec());
    assert_eq!(table.lookup_word(3, 9), Some(b"ok".to_vec()));
    assert_eq!(table.lookup_word(3, 10), None);
}

#[test]
fn call_lookup_returns_only_known_args() {
    let mut table = TranslationTable::default();
    table.insert_call(5, 12, 0, b"name".to_vec());
    assert_eq!(table.lookup_call_arg(5, 12, 0), Some(&b"name"[..]));
    assert_eq!(table.lookup_call_arg(5, 12, 7), None);
}

#[test]
fn aot_roundtrip_preserves_all_tables_and_tunnel() {
    use yu_format::text::TunnelTable;
    use yu_format::translation::yusub::Yusub;

    let mut table = TranslationTable::default();
    table.insert_word(2, 40, b"\x93\x5c".to_vec());
    table.insert_word(1, 10, b"hello".to_vec());
    table.insert_call(5, 12, 2, b"second".to_vec());
    table.insert_call(5, 12, 0, b"first".to_vec());
    table.insert_literal(7, 30, 4, 9, b"seg9".to_vec());
    table.insert_literal(7, 30, 4, 1, b"seg1".to_vec());
    table.insert_scenario(
        "Scenario\\Foo.TXT",
        12,
        vec![
            ScenarioUnit {
                seq: 0,
                kind: UnitKind::Macro,
                name: b"NAME".to_vec(),
                bytes: b"macro_arg".to_vec(),
            },
            ScenarioUnit {
                seq: 1,
                kind: UnitKind::Text,
                name: Vec::new(),
                bytes: b"text_body".to_vec(),
            },
        ],
    );
    let tunnel = TunnelTable::from_pairs([([0xf0, 0x40], '这'), ([0xf0, 0x41], '们')]).unwrap();
    let tunnel_opt = Some(tunnel.clone());
    let aot = Yusub {
        table: table.clone(),
        tunnel: tunnel_opt,
    };
    let bytes = aot.to_bytes().unwrap();
    let decoded = Yusub::from_bytes(&bytes).unwrap();
    assert_eq!(decoded.tunnel.as_ref().unwrap().digest(), tunnel.digest());
    assert_eq!(decoded.table.word_count(), 2);
    assert_eq!(decoded.table.call_count(), 1);
    assert_eq!(decoded.table.literals_count(), 1);
    assert_eq!(decoded.table.scenario_count(), 1);
    assert_eq!(decoded.table.lookup_word(2, 40), Some(b"\x93\x5c".to_vec()));
    assert_eq!(decoded.table.lookup_word(2, 41), None);

    let orig = table;
    assert_eq!(decoded.table.lookup_call_arg(5, 12, 0), orig.lookup_call_arg(5, 12, 0));
    assert_eq!(
        decoded.table.literals_for(7, 30),
        orig.literals_for(7, 30),
        "literal segments stay sorted and mapped"
    );
    assert_eq!(decoded.table.scenario_count(), orig.scenario_count());
    assert_eq!(decoded.table.scenario_count(), 1);

    let mut truncated = bytes.clone();
    truncated.truncate(bytes.len() - 10);
    assert!(Yusub::from_bytes(&truncated).is_err());
    let mut bad_magic = bytes;
    bad_magic[0] = b'X';
    assert!(Yusub::from_bytes(&bad_magic).is_err());
}

#[test]
fn speaker_name_prefixes_sort_and_roundtrip_through_yusub() {
    use yu_format::translation::yusub::Yusub;

    let mut table = TranslationTable::default();
    assert!(table.is_empty());
    table.insert_speaker_name_prefix(b"short:".to_vec(), b"S:".to_vec());
    table.insert_speaker_name_prefix(b"much-longer:".to_vec(), b"L:".to_vec());
    table.insert_speaker_name_prefix(b"same:".to_vec(), b"same:".to_vec());
    assert_eq!(table.speaker_name_prefixes().len(), 2);
    assert!(!table.is_empty());

    let encoded = Yusub { table, tunnel: None }.to_bytes().unwrap();
    let decoded = Yusub::from_bytes(&encoded).unwrap();
    assert_eq!(
        decoded.table.speaker_name_prefixes(),
        &[
            (b"much-longer:".to_vec(), b"L:".to_vec()),
            (b"short:".to_vec(), b"S:".to_vec()),
        ]
    );
}
