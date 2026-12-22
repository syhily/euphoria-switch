#![allow(clippy::unwrap_used)]

use yu_engine::patch::PatchSelection;
use yu_engine::project::Project;
use yu_engine::translation::load_bytes;
use yu_format::Codec;
use yu_vm::translation::yusub::Yusub;

#[test]
fn yusub_roundtrip_matches_json_loaded_translation_exactly() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let game = root.join("game");
    if !game.join("pac/bn.ypf").is_file() {
        return;
    }
    let project = Project::discover(&game, None).unwrap();
    let profile = PatchSelection::parse("tunnel").unwrap().profile(&project).unwrap();
    let source = project.open_source().unwrap();
    let json = r#"{
        "schema": "yuris-translate-1",
        "characters": [
            {"key": "c1", "script_id": 121, "pc": 4, "name_translation": "惠辅", "display_translation": "惠辅"}
        ],
        "choices": [
            {"key": "ch1", "script_id": 3, "pc": 9, "arg": 0, "translation": "まっすぐ帰る"}
        ],
        "literals": [
            {"key": "lit1", "script_id": 4, "pc": 8, "window": 1, "segment": 0, "translation": "合欢给帆刈叶的回信"},
            {"key": "lit2", "script_id": 4, "pc": 8, "window": 1, "segment": 1, "translation": "第二段字面量"}
        ],
        "text": [
            {"key": "w1", "script_id": 2, "pc": 15, "source": "word", "translation": "放眼望去，街灯全亮了"},
            {"key": "s1", "script_id": 0, "file": "scenario/a.txt", "line": 4, "seq": 0, "source": "scenario", "kind": "text", "translation": "第一行中文"},
            {"key": "s2", "script_id": 0, "file": "scenario/a.txt", "line": 4, "seq": 1, "source": "scenario", "kind": "macro", "macro": "mes", "translation": "第二行宏"}
        ]
    }"#.as_bytes();
    let key = project.resolve_script_key(Some(yu_engine::SCRIPT_KEY)).unwrap().bytes;
    let loaded = load_bytes(json, "test", &profile, source.as_ref(), None, key, false).unwrap();

    let mut expected_table = loaded.table;
    let encoded = Yusub {
        table: expected_table.clone(),
        display: loaded.display.clone(),
    }
    .to_bytes()
    .unwrap();

    let mut decoded = Yusub::from_bytes(&encoded).unwrap();
    assert_eq!(decoded.display.default, Codec::Cp932);
    assert_eq!(
        decoded.display.tunnel.as_ref().map(|t| t.digest()),
        loaded.display.tunnel.as_ref().map(|t| t.digest()),
        "yusub tunnel table must match the runtime-generated table"
    );
    assert_eq!(decoded.table.word_count(), expected_table.word_count());
    assert_eq!(decoded.table.call_count(), expected_table.call_count());
    assert_eq!(decoded.table.literals_count(), expected_table.literals_count());
    assert_eq!(decoded.table.scenario_count(), expected_table.scenario_count());

    assert_eq!(decoded.table.lookup_word(2, 15), expected_table.lookup_word(2, 15));
    assert_eq!(
        decoded.table.lookup_scenario("scenario/a.txt", 4),
        expected_table.lookup_scenario("scenario/a.txt", 4)
    );
    assert_eq!(decoded.table.literals_for(4, 8), expected_table.literals_for(4, 8));
    assert_eq!(
        decoded
            .table
            .translate_call_arg(121, 4, 0, yu_model::value::Value::Str(b"orig".to_vec())),
        expected_table.translate_call_arg(121, 4, 0, yu_model::value::Value::Str(b"orig".to_vec()))
    );
}
