#![allow(clippy::unwrap_used)]

use yu_format::script::scenario::UnitKind;
use yu_model::value::Value;
use yu_vm::translation::ScenarioUnit;
use yu_vm::translation::TranslationTable;
use yu_vm::translation::normalize_scenario_path;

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
    let stats = table.stats();
    assert_eq!(stats.word_hits, 1);
    assert_eq!(stats.word_misses, 1);
}

#[test]
fn scenario_lookup_is_path_and_line_exact() {
    let mut table = TranslationTable::default();
    table.insert_scenario(
        "scenario\\A.txt",
        2,
        vec![ScenarioUnit {
            seq: 0,
            kind: UnitKind::Text,
            name: Vec::new(),
            bytes: b"hi".to_vec(),
        }],
    );
    assert!(table.lookup_scenario("scenario/a.txt", 2).is_some());
    assert!(table.lookup_scenario("scenario/a.txt", 1).is_none());
    assert!(table.lookup_scenario("scenario/b.txt", 2).is_none());
}

#[test]
fn call_translation_replaces_only_strings_and_known_args() {
    let mut table = TranslationTable::default();
    table.insert_call(5, 12, 0, b"name".to_vec());
    assert_eq!(
        table.translate_call_arg(5, 12, 0, Value::Str(b"old".to_vec())),
        Value::Str(b"name".to_vec())
    );
    assert_eq!(table.translate_call_arg(5, 12, 0, Value::Int(1)), Value::Int(1));
    assert_eq!(
        table.translate_call_arg(5, 12, 7, Value::Str(b"x".to_vec())),
        Value::Str(b"x".to_vec())
    );
    let stats = table.stats();
    assert_eq!(stats.call_hits, 1);
    assert_eq!(stats.call_misses, 2);
}

#[test]
fn aot_roundtrip_preserves_all_tables_and_tunnel() {
    use yu_format::Codec;
    use yu_format::text::DisplayConfig;
    use yu_format::text::TunnelTable;
    use yu_vm::translation::yusub::Yusub;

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
    let display = DisplayConfig {
        default: Codec::Cp932,
        tunnel: Some(tunnel.clone()),
        transform: None,
    };
    let aot = Yusub {
        table: table.clone(),
        display,
    };
    let bytes = aot.to_bytes().unwrap();
    let mut decoded = Yusub::from_bytes(&bytes).unwrap();
    assert_eq!(decoded.display.default, Codec::Cp932);
    assert_eq!(decoded.display.tunnel.as_ref().unwrap().digest(), tunnel.digest());
    assert_eq!(decoded.table.word_count(), 2);
    assert_eq!(decoded.table.call_count(), 1);
    assert_eq!(decoded.table.literals_count(), 1);
    assert_eq!(decoded.table.scenario_count(), 1);
    assert_eq!(decoded.table.lookup_word(2, 40), Some(b"\x93\x5c".to_vec()));
    assert_eq!(decoded.table.lookup_word(2, 41), None);

    let mut orig = table;
    assert_eq!(
        decoded
            .table
            .translate_call_arg(5, 12, 0, yu_model::value::Value::Str(Vec::new())),
        orig.translate_call_arg(5, 12, 0, yu_model::value::Value::Str(Vec::new())),
    );
    assert_eq!(
        decoded.table.literals_for(7, 30),
        orig.literals_for(7, 30),
        "literal segments stay sorted and mapped"
    );
    assert_eq!(
        decoded.table.lookup_scenario("scenario/foo.txt", 12),
        orig.lookup_scenario("Scenario\\Foo.TXT", 12)
    );
    assert_eq!(decoded.table.scenario_count(), 1);

    let mut truncated = bytes.clone();
    truncated.truncate(bytes.len() - 10);
    assert!(Yusub::from_bytes(&truncated).is_err());
    let mut bad_magic = bytes;
    bad_magic[0] = b'X';
    assert!(Yusub::from_bytes(&bad_magic).is_err());
}
