#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::path::Path;

use yu_engine::translation::LoadedTranslation;
use yu_engine::translation::TranslationReport;
use yu_engine::translation::allocate_tunnel;
use yu_engine::translation::collect_pairs;
use yu_engine::translation::encode_text;
use yu_engine::translation::load;
use yu_engine::translation::valid_tunnel_pair;
use yu_format::Codec;
use yu_format::text::TunnelTable;

#[test]
fn characters_v2_separate_match_and_name_strings() {
    let path = std::env::temp_dir().join(format!("yu-translate-char-v2-{}.json", std::process::id()));
    std::fs::write(
        &path,
        r#"{"schema":"yuris-translate-2","characters":[
                {"codec":"utf8","key":"character:t:1","script_id":121,"pc":4,
                 "match_translation":" ？？？／惠辅 ","name_translation":" ？？？ "},
                {"codec":"utf8","key":"character:t:2","script_id":121,"pc":5,
                 "match_translation":"广播／叶"}
            ]}"#,
    )
    .unwrap();
    let source = yu_vfs::MemSource::new(yu_format::Codec::Cp932);
    let profile = yu_engine::patch::PatchProfile {
        text_default: Codec::Utf8,
        ..yu_engine::patch::PatchProfile::default()
    };
    let mut loaded = load(&path, &profile, &source, None, [0; 4], false).unwrap();
    let arg = |loaded: &mut LoadedTranslation, pc: u32, which: u32| -> Vec<u8> {
        loaded
            .table
            .lookup_call(121, pc)
            .unwrap()
            .into_iter()
            .find(|entry| entry.arg == which)
            .map(|entry| entry.bytes)
            .unwrap()
    };
    assert_eq!(arg(&mut loaded, 4, 0), " ？？？／惠辅 ".as_bytes());
    assert_eq!(arg(&mut loaded, 4, 1), " ？？？ ".as_bytes());

    assert_eq!(arg(&mut loaded, 5, 1), "广播".as_bytes());

    let mut loaded = load(&path, &profile, &source, None, [0; 4], true).unwrap();
    assert_eq!(arg(&mut loaded, 4, 0), " ？？？／惠辅 ".as_bytes());
    assert_eq!(arg(&mut loaded, 4, 1), "惠辅".as_bytes());

    assert_eq!(arg(&mut loaded, 5, 1), "叶".as_bytes());
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn legacy_v1_character_translation_maps_display_to_match() {
    let path = std::env::temp_dir().join(format!("yu-translate-char-v1-{}.json", std::process::id()));
    std::fs::write(
        &path,
        r#"{"schema":"yuris-translate-1","characters":[
                {"codec":"utf8","key":"character:t:1","script_id":121,"pc":4,
                 "display_translation":"？？？／惠辅","name_translation":"？？？"}
            ]}"#,
    )
    .unwrap();
    let source = yu_vfs::MemSource::new(yu_format::Codec::Cp932);
    let profile = yu_engine::patch::PatchProfile {
        text_default: Codec::Utf8,
        ..yu_engine::patch::PatchProfile::default()
    };
    let mut loaded = load(&path, &profile, &source, None, [0; 4], false).unwrap();
    assert_eq!(
        loaded
            .table
            .lookup_call(121, 4)
            .unwrap()
            .into_iter()
            .find(|entry| entry.arg == 0)
            .map(|entry| entry.bytes),
        Some("？？？／惠辅".as_bytes().to_vec())
    );
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn load_keeps_two_segment_prefix_and_ruby_verbatim() {
    let path = std::env::temp_dir().join(format!("yu-translate-name-tag-{}.json", std::process::id()));
    std::fs::write(
        &path,
        r#"{"schema":"yuris-translate-1","text":[{"codec":"utf8","key":"word:s1:pc2","line":1,"pc":2,"script_id":1,"source":"word","translation":"？？？／恵輔「≪専制／せんせい≫……」","unit":0}]}"#,
    )
    .unwrap();
    let source = yu_vfs::MemSource::new(yu_format::Codec::Cp932);
    let profile = yu_engine::patch::PatchProfile {
        text_default: Codec::Utf8,
        ..yu_engine::patch::PatchProfile::default()
    };
    let mut loaded = load(&path, &profile, &source, None, [0; 4], false).unwrap();
    assert_eq!(
        loaded.table.lookup_word(1, 2).unwrap(),
        "？？？／恵輔「≪専制／せんせい≫……」".as_bytes()
    );
    std::fs::remove_file(&path).unwrap();
}

#[test]
#[ignore = "requires local game scripts (game/pac) and packed translation (target/translate/translate.json)"]
fn true_name_data_flows_through_load_and_boot() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let packed = repo_root.join("target/translate/translate.json");
    assert!(
        repo_root.join("game/yscfg.dat").is_file() && packed.is_file(),
        "requires local game data and packed translation (pack-translation first)"
    );
    let project = yu_engine::project::Project::discover(&repo_root.join("game"), None).unwrap();
    let key = project.resolve_script_key(None).unwrap();
    let profile = yu_engine::patch::PatchSelection::parse("tunnel")
        .unwrap()
        .profile(&project)
        .unwrap();
    let source = project.open_source().unwrap();
    let aux = project.open_aux().unwrap();
    let mut loaded = load(&packed, &profile, source.as_ref(), Some(aux.as_ref()), key.bytes, false).unwrap();

    let codec = loaded.display.default;
    let tunnel = loaded.display.tunnel.clone();
    let decode = |bytes: &[u8]| -> String {
        let (chars, _) = match &tunnel {
            Some(table) => yu_format::text::TextCodec::with_tunnel(codec, table).decode_lossy(bytes),
            None => codec.decode_lossy(bytes),
        };
        chars.into_iter().collect()
    };
    let call = |loaded: &mut LoadedTranslation, pc: u32, which: u32| -> String {
        loaded
            .table
            .lookup_call(121, pc)
            .unwrap()
            .into_iter()
            .find(|entry| entry.arg == which)
            .map(|entry| decode(&entry.bytes))
            .unwrap()
    };

    assert_eq!(call(&mut loaded, 5, 0), "？？？／惠辅");
    assert_eq!(call(&mut loaded, 5, 1), "？？？");
    assert_eq!(call(&mut loaded, 142, 0), "隔壁班的少女／凛音");
    assert_eq!(call(&mut loaded, 142, 1), "隔壁班的少女");

    for (pc, expected) in [(0u32, "："), (1, "："), (2, "（")] {
        let segments = loaded.table.literals_for(121, pc);
        let bytes = segments
            .iter()
            .flat_map(|(_, segs)| segs.iter().map(|seg| seg.bytes.as_slice()))
            .next()
            .expect("mark literal 存在");
        assert_eq!(decode(bytes), expected, "pc{pc} 的识别记号应为 {expected}");
    }

    assert_eq!(
        decode(&loaded.table.lookup_word(138, 256).unwrap()),
        "？？？／惠辅：“呜……”"
    );
    assert_eq!(
        decode(&loaded.table.lookup_word(139, 25).unwrap()),
        "帆刈叶。我的青梅竹马。"
    );
    assert!(
        !decode(&loaded.table.lookup_word(139, 21).unwrap()).contains('≪'),
        "translations must not leave ruby notation behind"
    );

    let mut true_loaded = load(&packed, &profile, source.as_ref(), Some(aux.as_ref()), key.bytes, true).unwrap();
    assert_eq!(call(&mut true_loaded, 5, 0), "？？？／惠辅");
    assert_eq!(call(&mut true_loaded, 5, 1), "惠辅");
    assert_eq!(call(&mut true_loaded, 142, 1), "凛音");

    let mut vm = yu_vm::Vm::boot_with_aux(
        source,
        Some(aux),
        yu_vm::BootConfig {
            entry_label: "SYSTEM_START".into(),
            script_key: key.bytes,
            codecs: profile.codecs(),
            display: loaded.display.clone(),
            translation: Some(loaded.table),
            ..yu_vm::BootConfig::default()
        },
    )
    .unwrap();
    for frame in 0..600u32 {
        let _ = vm.tick_at(frame, &yu_model::input::InputTimeline::new());
    }
    let mut found_match = false;
    let mut found_display = false;
    for (_var, slot) in vm.store().iter() {
        for value in slot.to_values() {
            if let yu_model::value::Value::Str(bytes) = value {
                let text = decode(&bytes);
                found_match |= text.contains("？？？／惠辅");

                found_display |= text.contains("小小的合欢");
            }
        }
    }
    assert!(found_match, "boot 后注册表应含两段式匹配串 `？？？／惠辅`");
    assert!(found_display, "boot 后注册表应含显示串 `小小的合欢`");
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
