#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::path::Path;

use yu_devtools::translation::TranslationReport;
use yu_devtools::translation::allocate_tunnel;
use yu_devtools::translation::collect_pairs;
use yu_devtools::translation::compile;
use yu_devtools::translation::compile_dir;
use yu_devtools::translation::encode_text;
use yu_devtools::translation::valid_tunnel_pair;
use yu_engine::SCRIPT_KEY;
use yu_engine::patch::PatchProfile;
use yu_engine::patch::PatchSelection;
use yu_engine::project::Project;
use yu_format::Codec;
use yu_format::json;
use yu_format::json::Value;
use yu_format::text::TunnelTable;
use yu_vm::translation::yusub::Yusub;

fn call_bytes(table: &mut yu_vm::translation::TranslationTable, pc: u32, arg: u32) -> Vec<u8> {
    table
        .lookup_call(121, pc)
        .unwrap()
        .into_iter()
        .find(|entry| entry.arg == arg)
        .map(|entry| entry.bytes)
        .unwrap()
}

#[test]
fn characters_v2_separate_match_and_name_strings() {
    let document: Value = json::parse(
        r#"{"schema":"yuris-translate-2","characters":[
                {"codec":"utf8","key":"character:t:1","script_id":121,"pc":4,
                 "match_translation":" ？？？／惠辅 ","name_translation":" ？？？ "},
                {"codec":"utf8","key":"character:t:2","script_id":121,"pc":5,
                 "match_translation":"广播／叶"}
            ]}"#,
    )
    .unwrap();
    let source = yu_vfs::MemSource::new(yu_format::Codec::Cp932);
    let profile = PatchProfile {
        text_default: Codec::Utf8,
        ..PatchProfile::default()
    };
    let mut loaded = compile(&document, "test", &profile, &source, [0; 4], false).unwrap();
    assert_eq!(call_bytes(&mut loaded.table, 4, 0), " ？？？／惠辅 ".as_bytes());
    assert_eq!(call_bytes(&mut loaded.table, 4, 1), " ？？？ ".as_bytes());
    assert_eq!(call_bytes(&mut loaded.table, 5, 1), "广播".as_bytes());

    let mut loaded = compile(&document, "test", &profile, &source, [0; 4], true).unwrap();
    assert_eq!(call_bytes(&mut loaded.table, 4, 1), "惠辅".as_bytes());
    assert_eq!(call_bytes(&mut loaded.table, 5, 1), "叶".as_bytes());
}

#[test]
fn legacy_v1_character_translation_maps_display_to_match() {
    let document: Value = json::parse(
        r#"{"schema":"yuris-translate-1","characters":[
                {"codec":"utf8","key":"character:t:1","script_id":121,"pc":4,
                 "display_translation":"？？？／惠辅","name_translation":"？？？"}
            ]}"#,
    )
    .unwrap();
    let source = yu_vfs::MemSource::new(yu_format::Codec::Cp932);
    let profile = PatchProfile {
        text_default: Codec::Utf8,
        ..PatchProfile::default()
    };
    let mut loaded = compile(&document, "test", &profile, &source, [0; 4], false).unwrap();
    assert_eq!(call_bytes(&mut loaded.table, 4, 0), "？？？／惠辅".as_bytes());
}

#[test]
fn load_keeps_two_segment_prefix_and_ruby_verbatim() {
    let document: Value = json::parse(
        r#"{"schema":"yuris-translate-1","text":[{"codec":"utf8","key":"word:s1:pc2","line":1,"pc":2,"script_id":1,"source":"word","translation":"？？？／恵輔「≪専制／せんせい≫……」","unit":0}]}"#,
    )
    .unwrap();
    let source = yu_vfs::MemSource::new(yu_format::Codec::Cp932);
    let profile = PatchProfile {
        text_default: Codec::Utf8,
        ..PatchProfile::default()
    };
    let mut loaded = compile(&document, "test", &profile, &source, [0; 4], false).unwrap();
    assert_eq!(
        loaded.table.lookup_word(1, 2).unwrap(),
        "？？？／恵輔「≪専制／せんせい≫……」".as_bytes()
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
    assert!(
        !allocated
            .iter()
            .any(|(pair, _)| source.contains(pair) || !valid_tunnel_pair(*pair))
    );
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
fn gbk_encoding_requires_direct_bytes() {
    let mut report = TranslationReport::default();
    let bytes = encode_text("中文", Codec::Gbk, None, "t", &mut report).unwrap();
    assert_eq!(bytes, b"\xD6\xD0\xCE\xC4");
    assert!(encode_text("\u{20000}", Codec::Gbk, None, "t", &mut report).is_err());
}

#[test]
fn utf8_encoding_writes_bytes_without_tunnel() {
    let mut report = TranslationReport::default();
    let bytes = encode_text("中文Aあ", Codec::Utf8, None, "t", &mut report).unwrap();
    assert_eq!(bytes, "中文Aあ".as_bytes());

    let emoji = encode_text("🎮", Codec::Utf8, None, "t", &mut report).unwrap();
    assert_eq!(emoji, "🎮".as_bytes());
    assert!(report.warnings.is_empty());
}

#[test]
fn encoding_prefers_direct_codec_then_tunnel() {
    let mut report = TranslationReport::default();
    let direct = encode_text("Aあ", Codec::Cp932, None, "t", &mut report).unwrap();
    assert_eq!(direct, b"A\x82\xa0");
    let tunnel = TunnelTable::from_pairs([([0xf0, 0x40], '这')]).unwrap();
    let mixed = encode_text("A这", Codec::Cp932, Some(&tunnel), "t", &mut report).unwrap();
    assert_eq!(mixed, b"A\xF0\x40");
}

#[test]
fn yusub_roundtrip_preserves_compiled_translation_and_tunnel() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let game = root.join("game");
    if !game.join("pac/bn.ypf").is_file() {
        return;
    }
    let project = Project::discover(&game, None).unwrap();
    let profile = PatchSelection::parse("tunnel").unwrap().profile(&project).unwrap();
    let source = project.open_source().unwrap();
    let key = project.resolve_script_key(Some(SCRIPT_KEY)).unwrap().bytes;
    let loaded = compile_dir(
        &root.join("localization/translate"),
        &profile,
        source.as_ref(),
        key,
        false,
    )
    .unwrap();

    let expected_words = loaded.table.word_count();
    let expected_calls = loaded.table.call_count();
    let expected_literals = loaded.table.literals_count();
    let expected_scenarios = loaded.table.scenario_count();
    let expected_tunnel_digest = loaded.display.tunnel.as_ref().map(TunnelTable::digest);
    assert!(expected_words > 0);
    assert!(expected_tunnel_digest.is_some());

    let encoded = Yusub {
        table: loaded.table,
        display: loaded.display,
    }
    .to_bytes()
    .unwrap();
    let mut decoded = Yusub::from_bytes(&encoded).unwrap();
    assert_eq!(decoded.display.default, Codec::Cp932);
    assert_eq!(
        decoded.display.tunnel.as_ref().map(TunnelTable::digest),
        expected_tunnel_digest
    );
    assert_eq!(decoded.table.word_count(), expected_words);
    assert_eq!(decoded.table.call_count(), expected_calls);
    assert_eq!(decoded.table.literals_count(), expected_literals);
    assert_eq!(decoded.table.scenario_count(), expected_scenarios);

    let name_arg = call_bytes(&mut decoded.table, 5, 1);
    let tunnel = decoded.display.tunnel.as_ref().unwrap();
    let (chars, invalid) = yu_format::text::TextCodec::with_tunnel(Codec::Cp932, tunnel).decode_lossy(&name_arg);
    assert_eq!(invalid, 0);
    assert_eq!(chars.into_iter().collect::<String>(), "？？？");
}
