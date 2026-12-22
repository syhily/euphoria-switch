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
