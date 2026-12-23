#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::path::Path;

use yu_format::json;
use yu_format::json::Value;
use yu_format::text::TunnelTable;
use yu_format::translation::yusub::Yusub;
use yu_translate::compile::TranslationReport;
use yu_translate::compile::allocate_tunnel;
use yu_translate::compile::collect_pairs;
use yu_translate::compile::compile;
use yu_translate::compile::compile_dir;
use yu_translate::compile::encode_text;

fn call_bytes(table: &yu_format::translation::TranslationTable, pc: u32, arg: u32) -> Vec<u8> {
    table.lookup_call_arg(121, pc, arg).unwrap_or_default().to_vec()
}

#[test]
fn characters_v2_separate_match_and_name_strings() {
    let document: Value = json::parse(
        r#"{"schema":"yuris-translate-2","characters":[
                {"key":"character:t:1","script_id":121,"pc":4,
                 "match_translation":" ？？？／恵輔 ","name_translation":" ？？？ "},
                {"key":"character:t:2","script_id":121,"pc":5,
                 "match_translation":"千尋／葉"}
            ]}"#,
    )
    .unwrap();
    let source = yu_vfs::MemSource::new();
    let loaded = compile(&document, "test", &source, [0; 4], false).unwrap();
    assert_eq!(
        call_bytes(&loaded.table, 4, 0),
        yu_format::codec::encode(" ？？？／恵輔 ", b"test").unwrap()
    );
    assert_eq!(
        call_bytes(&loaded.table, 4, 1),
        yu_format::codec::encode(" ？？？ ", b"test").unwrap()
    );
    assert_eq!(
        call_bytes(&loaded.table, 5, 1),
        yu_format::codec::encode("千尋", b"test").unwrap()
    );

    let loaded = compile(&document, "test", &source, [0; 4], true).unwrap();
    assert_eq!(
        call_bytes(&loaded.table, 4, 1),
        yu_format::codec::encode("恵輔", b"test").unwrap()
    );
    assert_eq!(
        call_bytes(&loaded.table, 5, 1),
        yu_format::codec::encode("葉", b"test").unwrap()
    );
}

#[test]
fn legacy_v1_character_translation_maps_display_to_match() {
    let document: Value = json::parse(
        r#"{"schema":"yuris-translate-1","characters":[
                {"key":"character:t:1","script_id":121,"pc":4,
                 "display_translation":"？？？／恵輔","name_translation":"？？？"}
            ]}"#,
    )
    .unwrap();
    let source = yu_vfs::MemSource::new();
    let loaded = compile(&document, "test", &source, [0; 4], false).unwrap();
    assert_eq!(
        call_bytes(&loaded.table, 4, 0),
        yu_format::codec::encode("？？？／恵輔", b"test").unwrap()
    );
}

#[test]
fn load_keeps_two_segment_prefix_and_ruby_verbatim() {
    let document: Value = json::parse(
        r#"{"schema":"yuris-translate-1","text":[{"key":"word:s1:pc2","line":1,"pc":2,"script_id":1,"source":"word","translation":"？？？／恵輔「≪専制／せんせい≫……」","unit":0}]}"#,
    )
    .unwrap();
    let source = yu_vfs::MemSource::new();
    let loaded = compile(&document, "test", &source, [0; 4], false).unwrap();
    assert_eq!(
        loaded.table.lookup_word(1, 2).unwrap(),
        yu_format::codec::encode("？？？／恵輔「≪専制／せんせい≫……」", b"test").unwrap()
    );
}

#[test]
fn pair_scan_marks_valid_cp932_pairs() {
    let mut used = BTreeSet::new();
    collect_pairs(b"ab\x82\xa0\x81\x5ccd", &mut used);
    assert!(used.contains(&[0x82, 0xa0]));
    assert!(used.contains(&[0x81, 0x5c]));
    assert!(!used.contains(&[0x61, 0x62]));
}

#[test]
fn tunnel_allocation_skips_source_and_forbidden_pairs() {
    let mut source = BTreeSet::new();
    source.insert(yu_format::text::idx_to_code_point(0));
    let (allocated, mapping) = allocate_tunnel(['这', '们'].into_iter(), None, &source).unwrap();
    assert_eq!(allocated.len(), 2);
    assert!(allocated.iter().all(|(pair, _)| !source.contains(pair)));
    assert!(TunnelTable::from_pairs(allocated.iter().copied()).is_ok());
    assert_eq!(mapping.len(), 2);
}

#[test]
fn tunnel_reuses_existing_mapping() {
    let base = TunnelTable::from_pairs([([0xf0, 0x40], '这')]).unwrap();
    let (allocated, mapping) = allocate_tunnel(['这', '们'].into_iter(), Some(&base), &BTreeSet::new()).unwrap();
    assert_eq!(mapping[&'这'], [0xf0, 0x40]);
    assert_eq!(allocated.len(), 1);
}

#[test]
fn encoding_prefers_direct_codec_then_tunnel() {
    let mut report = TranslationReport::default();
    let direct = encode_text("Aあ", None, "t", &mut report).unwrap();
    assert_eq!(direct, b"A\x82\xa0");
    let tunnel = TunnelTable::from_pairs([([0xf0, 0x40], '这')]).unwrap();
    let mixed = encode_text("A这", Some(&tunnel), "t", &mut report).unwrap();
    assert_eq!(mixed, b"A\xF0\x40");
}

#[test]
fn yusub_roundtrip_preserves_compiled_translation_and_tunnel() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let game = root.join("game");
    if !game.join("pac/bn.ypf").is_file() {
        return;
    }
    let source = yu_translate::compile::open_game_source(&game).unwrap();
    let loaded = compile_dir(
        &root.join("localization/translate"),
        source.as_ref(),
        yu_format::key::SCRIPT_KEY,
        false,
    )
    .unwrap();

    let expected_words = loaded.table.word_count();
    let expected_calls = loaded.table.call_count();
    let expected_literals = loaded.table.literals_count();
    let expected_scenarios = loaded.table.scenario_count();
    let expected_tunnel_digest = loaded.tunnel.as_ref().map(TunnelTable::digest);
    assert!(expected_words > 0);
    assert!(expected_tunnel_digest.is_some());

    let encoded = Yusub {
        table: loaded.table,
        tunnel: loaded.tunnel,
    }
    .to_bytes()
    .unwrap();
    let decoded = Yusub::from_bytes(&encoded).unwrap();
    assert_eq!(decoded.tunnel.as_ref().map(TunnelTable::digest), expected_tunnel_digest);
    assert_eq!(decoded.table.word_count(), expected_words);
    assert_eq!(decoded.table.call_count(), expected_calls);
    assert_eq!(decoded.table.literals_count(), expected_literals);
    assert_eq!(decoded.table.scenario_count(), expected_scenarios);

    let name_arg = call_bytes(&decoded.table, 5, 1);
    let tunnel = decoded.tunnel.as_ref().unwrap();
    let (chars, invalid) = yu_format::text::TextCodec::with_tunnel(tunnel).decode_lossy(&name_arg);
    assert_eq!(invalid, 0);
    assert_eq!(chars.into_iter().collect::<String>(), "？？？");
}

#[test]
fn two_part_speaker_prefixes_compile_with_mark_and_true_name_mode() {
    let document: Value = json::parse(
        r#"{"schema":"yuris-translate-2",
            "meta":{"text_pipeline":{"mark_map":{"「":"：","『":"：","（":"（"}}},
            "characters":[
                {"key":"character:t:1","script_id":121,"pc":4,
                 "match_translation":"？？？／恵輔","name_translation":"？？？"},
                {"key":"character:t:2","script_id":121,"pc":5,
                 "match_translation":"恵輔","name_translation":"恵輔"}
            ]}"#,
    )
    .unwrap();
    let source = yu_vfs::MemSource::new();

    let hidden = compile(&document, "test", &source, [0; 4], false).unwrap();
    assert_eq!(
        hidden.table.speaker_name_prefixes(),
        &[
            (
                yu_format::codec::encode("？？？／恵輔：", b"test").unwrap(),
                yu_format::codec::encode("？？？：", b"test").unwrap(),
            ),
            (
                yu_format::codec::encode("？？？／恵輔（", b"test").unwrap(),
                yu_format::codec::encode("？？？（", b"test").unwrap(),
            ),
        ]
    );

    let revealed = compile(&document, "test", &source, [0; 4], true).unwrap();
    assert_eq!(
        revealed.table.speaker_name_prefixes(),
        &[
            (
                yu_format::codec::encode("？？？／恵輔：", b"test").unwrap(),
                yu_format::codec::encode("恵輔：", b"test").unwrap(),
            ),
            (
                yu_format::codec::encode("？？？／恵輔（", b"test").unwrap(),
                yu_format::codec::encode("恵輔（", b"test").unwrap(),
            ),
        ]
    );
}
