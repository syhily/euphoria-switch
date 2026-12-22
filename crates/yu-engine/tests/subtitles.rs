#![allow(clippy::unwrap_used)]

use std::path::Path;

use yu_engine::subtitles::SubtitleRasterizer;
use yu_engine::subtitles::SubtitleStore;
use yu_engine::subtitles::normalize_stem;
use yu_engine::subtitles::parse_ass;
use yu_test_support::repo_bytes;

const SAMPLE: &str = "\u{feff}[Script Info]\r\nTitle: t\r\n\r\n\
        [Aegisub Project Garbage]\r\nAudio File: miy_comment.ogg\r\n\r\n\
        [V4+ Styles]\r\nFormat: Name, Fontname\r\nStyle: Default,黑体\r\n\r\n\
        [Events]\r\n\
        Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\r\n\
        Dialogue: 0,0:00:00.29,0:00:02.10,Default,,0,0,0,,各位。\r\n\
        Dialogue: 0,0:00:02.10,0:00:07.50,Default,,0,0,0,,通关游戏的各位，{\\i1}大家好{\\i0}。\\N下一行。\r\n\
        Dialogue: 0,0:00:07.50,0:00:17.78,Default,,0,0,0,,带逗号,的文本\r\n\
        Dialogue: 0,0:00:17.78,0:00:17.78,Default,,0,0,0,,零长\r\n";

#[test]
fn parses_dialogues_with_tags_and_commas() {
    let track = parse_ass(SAMPLE.as_bytes()).unwrap();
    assert_eq!(track.lines.len(), 3, "zero-length subtitles are dropped");
    assert_eq!(track.lines[0].start_ms, 290);
    assert_eq!(track.lines[0].end_ms, 2_100);
    assert_eq!(track.lines[0].text, "各位。");
    assert_eq!(track.lines[1].text, "通关游戏的各位，大家好。\n下一行。");
    assert_eq!(track.lines[2].text, "带逗号,的文本");
}

#[test]
fn line_at_is_start_inclusive_end_exclusive() {
    let track = parse_ass(SAMPLE.as_bytes()).unwrap();
    assert!(track.line_at(0).is_none());
    assert_eq!(track.line_at(290).unwrap().0, 0);

    assert_eq!(track.line_at(2_100).unwrap().0, 1);
    assert_eq!(track.line_at(2_099).unwrap().0, 0);
    assert_eq!(track.line_at(17_779).map(|(i, _)| i), Some(2));
    assert!(track.line_at(17_780).is_none(), "the last entry's end is excluded");
}

#[test]
fn bad_time_is_explicit_error() {
    let src = "[Events]\nFormat: Layer, Start, End, Text\nDialogue: 0,x,1,,文本\n";
    assert!(parse_ass(src.as_bytes()).is_err());
}

#[test]
fn stems_match_game_resources() {
    assert_eq!(normalize_stem(b"pac/OP.ypf").as_deref(), Some("op"));
    assert_eq!(normalize_stem(b"pac\\OP.ypf").as_deref(), Some("op"));
    assert_eq!(normalize_stem(b"voice/nem_comment.ogg").as_deref(), Some("nem_comment"));
    assert_eq!(normalize_stem(b"voice/kan_coment.ogg").as_deref(), Some("kan_coment"));
    assert_eq!(normalize_stem(b"NAT_COMMENTE.ASS").as_deref(), Some("nat_commente"));
    assert_eq!(normalize_stem(b"bare").as_deref(), Some("bare"));
    assert_eq!(normalize_stem(b"dir/.hidden"), None);
    assert_eq!(normalize_stem(b""), None);
}

#[test]
fn track_lookup_is_case_insensitive_by_stem() {
    let mut store = SubtitleStore::default();
    let track = parse_ass(SAMPLE.as_bytes()).unwrap();
    store.tracks.insert("op".to_string(), track);
    assert!(store.track_for_key(b"pac/OP.ypf").is_some());
    assert!(store.track_for_key(b"op.mpg").is_some());
    assert!(store.track_for_key(b"voice/nem_comment.ogg").is_none());
}

#[test]
fn load_dir_maps_by_file_stem() {
    let base = std::env::temp_dir().join(format!("yu-subtitles-{}", std::process::id()));
    std::fs::create_dir_all(&base).unwrap();
    std::fs::write(base.join("OP.ASS"), SAMPLE.as_bytes()).unwrap();
    std::fs::write(base.join("empty.ass"), b"[Events]\n").unwrap();
    std::fs::write(base.join("readme.txt"), b"not a subtitle").unwrap();
    let store = SubtitleStore::load_dir(&base).unwrap();
    assert_eq!(store.track_names(), vec!["op"]);
    std::fs::remove_dir_all(&base).unwrap();
}

#[test]
fn missing_dir_is_none() {
    assert!(SubtitleStore::load_dir(Path::new("/nonexistent-dir-for-test")).is_none());
}

#[test]
fn rasterizer_falls_back_to_first_face_without_installed_engine_default_fonts() {
    let fonts = vec![
        std::sync::Arc::new(repo_bytes!("/localization/fonts/OPPOSans.ttf").to_vec()),
        std::sync::Arc::new(repo_bytes!("/localization/fonts/MiSans.ttf").to_vec()),
    ];
    let mut raster = SubtitleRasterizer::new(&fonts, 768).unwrap();
    let bitmap = raster.render("各位好");
    assert!(bitmap.width > 10 && bitmap.height > 10);
    assert!(bitmap.rgba.chunks_exact(4).any(|px| px[3] > 0));
}

#[test]
fn rasterizer_prefers_opposans_even_when_listed_second_and_renders_kana_via_fallback() {
    let oppo = std::sync::Arc::new(repo_bytes!("/localization/fonts/OPPOSans.ttf").to_vec());
    let misans = std::sync::Arc::new(repo_bytes!("/localization/fonts/MiSans.ttf").to_vec());
    let mut ordered_second = SubtitleRasterizer::new(&[misans.clone(), oppo.clone()], 768).unwrap();
    let mut oppo_only = SubtitleRasterizer::new(&[oppo], 768).unwrap();
    let mut misans_first = SubtitleRasterizer::new(&[misans], 768).unwrap();

    let han = "纯白暗阎牢笼";
    let a = ordered_second.render(han);
    let b = oppo_only.render(han);
    let c = misans_first.render(han);
    assert_eq!(a.width, b.width, "OPPO Sans should be the primary subtitle face");
    assert_eq!(
        a.rgba, b.rgba,
        "listing MiSans first must not change Chinese glyph shapes"
    );
    assert_ne!(a.rgba, c.rgba, "MiSans renders Chinese with a different typeface");

    let kana = ordered_second.render("あいうえお");
    assert!(
        kana.rgba.chunks_exact(4).any(|px| px[3] > 0),
        "kana must render via fallback face"
    );
}

#[test]
fn rasterizer_rejects_missing_font_bytes() {
    let err = match SubtitleRasterizer::new(&[], 720) {
        Ok(_) => panic!("empty font list must be rejected"),
        Err(err) => err,
    };
    assert!(err.contains("no host font bytes"));
}
