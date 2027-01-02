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
    assert_eq!(store.tracks.keys().map(String::as_str).collect::<Vec<_>>(), vec!["op"]);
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

#[test]
fn rasterizer_keeps_single_glyph_inside_bitmap_with_outline() {
    let fonts = vec![
        std::sync::Arc::new(repo_bytes!("/localization/fonts/OPPOSans.ttf").to_vec()),
        std::sync::Arc::new(repo_bytes!("/localization/fonts/MiSans.ttf").to_vec()),
    ];
    let mut raster = SubtitleRasterizer::new(&fonts, 768).unwrap();
    for ch in ["も", "何", "満", "A"] {
        let bitmap = raster.render(ch);
        let non_zero = bitmap.rgba.chunks_exact(4).filter(|px| px[3] > 0).count();
        let opaque = bitmap.rgba.chunks_exact(4).filter(|px| px[3] > 128).count();
        assert!(
            non_zero > 80,
            "single glyph {ch} must be drawn inside the bitmap, not clipped away at the right edge (got {non_zero} non-zero alpha pixels out of {}x{})",
            bitmap.width,
            bitmap.height
        );
        assert!(
            opaque > 40,
            "glyph {ch} fill should be visible (got {opaque} opaque pixels)"
        );
        let transparent_px = bitmap.rgba.chunks_exact(4).filter(|px| px[3] == 0).count();
        assert!(transparent_px > 0, "background around {ch} must stay transparent");
    }
}

#[test]
fn rasterizer_draws_black_outline_around_white_glyphs() {
    let fonts = vec![std::sync::Arc::new(
        repo_bytes!("/localization/fonts/OPPOSans.ttf").to_vec(),
    )];
    let mut raster = SubtitleRasterizer::new(&fonts, 768).unwrap();
    let bitmap = raster.render("永");
    let mut dark_opaque = 0usize;
    let mut white_opaque = 0usize;
    for px in bitmap.rgba.chunks_exact(4) {
        if px[3] < 200 {
            continue;
        }
        if px[0] < 40 && px[1] < 40 && px[2] < 40 {
            dark_opaque += 1;
        } else if px[0] > 220 && px[1] > 220 && px[2] > 220 {
            white_opaque += 1;
        }
    }
    assert!(white_opaque > 50, "glyph fill should be white");
    assert!(
        dark_opaque > 50,
        "subtitle outline should be drawn in black, got {dark_opaque}"
    );
}

#[test]
fn voice_track_lookup_excludes_op_movie_subtitles_for_bgm() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../localization/subtitles");
    if !root.is_dir() {
        return;
    }
    let files = std::fs::read_dir(&root)
        .unwrap()
        .flatten()
        .map(|entry| {
            (
                entry.file_name().to_string_lossy().into_owned().into_bytes(),
                std::fs::read(entry.path()).unwrap(),
            )
        })
        .collect::<Vec<_>>();
    let refs: Vec<(&[u8], &[u8])> = files.iter().map(|(n, b)| (n.as_slice(), b.as_slice())).collect();
    let store = SubtitleStore::from_files(refs).unwrap();
    assert!(store.track_for_key(b"bgm/op").is_some());
    assert!(
        store.voice_track_for_key(b"bgm/op").is_none(),
        "OP.ASS has Audio File ../video/OP.MPG, so BGM bgm/op must not match its lyric lines outside movie playback"
    );
    assert!(
        store.voice_track_for_key(b"pac/OP.ypf").is_none(),
        "OP movie container is not a voice layer"
    );
    assert!(
        store.voice_track_for_key(b"voice/kan_coment.ogg").is_some(),
        "staff commentary voices still resolve for non-movie subtitle display"
    );
}

#[test]
fn subtitle_overlay_keeps_background_pixels_under_transparent_texels() {
    use std::rc::Rc;

    use yu_gfx::Layer;
    use yu_gfx::LayerId;
    use yu_gfx::LayerKind;
    use yu_gfx::SizeU32;
    use yu_gfx::TextureRef;
    use yu_gfx::layer::SubtitleOverlay;
    use yu_gfx::layer::Transform;
    use yu_gfx::op::Op;
    use yu_gfx::pass::Pass;
    use yu_gfx::pass::PassTarget;
    use yu_gfx::state::GfxConfig;
    use yu_gfx::state::GfxState;
    use yu_gfx::table::ParamTable;
    use yu_model::tables::YscmTable;
    use yu_render::core::TextureStore;
    use yu_test_support::soft::render::SoftRenderer;
    use yu_vfs::MemSource;

    let table = yu_format::script::yscm::CommandTable {
        version: 474,
        commands: Vec::new(),
        messages: Vec::new(),
        key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
    };
    let params = ParamTable::new(YscmTable::from_format(table).unwrap());
    let mut gfx = GfxState::new(params, GfxConfig::new(yu_gfx::frame::Viewport::new(32, 32)));
    gfx.set_subtitle_overlay(Some(SubtitleOverlay {
        asset: b"sub_tex".to_vec(),
        rect: yu_gfx::RectI {
            x: 8,
            y: 8,
            width: 16,
            height: 16,
        },
    }));
    let mut sub_layer: Option<Rc<Layer>> = None;
    for l in gfx.frame().layers {
        if l.id.display() == ":/SUBTITLE" {
            sub_layer = Some(l);
        }
    }
    let sub = sub_layer.expect("GfxState emits :/SUBTITLE");

    let mut store = TextureStore::new(Box::new(MemSource::new()), Vec::new());
    store.insert_rgba(b"sub_tex", 16, 16, vec![0u8; 16 * 16 * 4]);

    let mut frame = yu_gfx::CompositorFrame::new(1, yu_gfx::frame::Viewport::new(32, 32));
    frame.clear = yu_gfx::frame::Clear::explicit([0, 0, 0, 255]);
    let bg = Rc::new(Layer {
        id: LayerId::new("bg"),
        kind: LayerKind::Image {
            size: Some(SizeU32 { width: 32, height: 32 }),
        },
        texture: TextureRef::SolidBlack1x1,
        fill: Some([30, 200, 40, 255]),
        transform: Transform {
            x: 0.0,
            y: 0.0,
            ..Default::default()
        },
        ..Layer::default()
    });
    frame.layers = vec![bg.clone(), sub.clone()];
    frame.passes = vec![Pass {
        target: PassTarget::Screen,
        ops: vec![Op::Layer(bg), Op::Layer(sub)],
        clear: None,
    }];
    let out = SoftRenderer::new(store).render_frame(&frame);
    let center = (16 * 32 + 16) * 4;
    assert_eq!(
        &out.surface.rgba[center..center + 4],
        &[30, 200, 40, 255],
        "transparent subtitle texels must never overwrite the background with black"
    );
}

#[test]
fn playing_bgm_op_outside_movie_never_spawns_subtitle_layer() {
    use std::sync::Arc;
    use std::sync::Mutex;

    use yu_engine::engine::AudioOut;
    use yu_engine::engine::Engine;
    use yu_engine::engine::EngineOptions;
    use yu_engine::project::Project;
    use yu_engine::subtitles::SubtitleStore;
    use yu_sound::SoundCommand;
    use yu_sound::SoundState;

    struct Handle(Arc<Mutex<Option<Arc<Mutex<SoundState>>>>>);
    impl AudioOut for Handle {
        fn attach(&mut self, state: Arc<Mutex<SoundState>>) {
            *self.0.lock().unwrap() = Some(state);
        }
        fn detach(&mut self) {}
    }

    let root = std::env::temp_dir().join(format!("yu-sub-bgm-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    yu_test_support::synthetic::write_engine_fixture(&root).unwrap();
    std::fs::create_dir_all(root.join("bgm")).unwrap();
    std::fs::create_dir_all(root.join("voice")).unwrap();
    let ogg = include_bytes!("../../yu-sound/tests/test_fixtures/seek_long.bin");
    std::fs::write(root.join("bgm/op.ogg"), ogg).unwrap();
    std::fs::write(root.join("voice/kan_coment.ogg"), ogg).unwrap();

    let ass_op2 = b"[Events]\nFormat: Layer, Start, End, Text\nDialogue: 0,0:00:00.10,0:00:01.80,OP lyric\n";
    let mut ass_op = b"[Script Info]\nAudio File: ../video/OP.MPG\n".to_vec();
    ass_op.extend_from_slice(ass_op2);

    let ass_voice = b"[Script Info]\nAudio File: kan_coment.ogg\n[Events]\nFormat: Layer, Start, End, Text\nDialogue: 0,0:00:00.10,0:00:01.80,comment line\n";
    let store =
        SubtitleStore::from_files([(&b"OP.ASS"[..], &ass_op[..]), (&b"KAN_COMENT.ASS"[..], &ass_voice[..])]).unwrap();

    let opts = EngineOptions {
        render: true,
        subtitle_store: Some(store),
        font_bytes: vec![std::sync::Arc::new(
            repo_bytes!("/localization/fonts/OPPOSans.ttf").to_vec(),
        )],
        ..EngineOptions::default()
    };
    let project = Project::discover(&root, None).unwrap();
    let tuning = opts.tuning;
    let mut engine = Engine::with_renderer(project, opts, move |store| {
        yu_test_support::soft::SoftRenderer::new_with_tuning(store, tuning)
    })
    .unwrap();
    let handle_slot = Arc::new(Mutex::new(None));
    engine.attach_audio(Box::new(Handle(Arc::clone(&handle_slot))));
    let sound = handle_slot
        .lock()
        .unwrap()
        .clone()
        .expect("engine sound state attached");

    for _ in 0..30 {
        engine.tick().unwrap();
    }

    {
        let mut snd = sound.lock().unwrap();
        snd.apply_sound(&SoundCommand {
            id: b"BGM_OP".to_vec(),
            file: Some(b"bgm/op".to_vec()),
            file_present: true,
            e: None,
            play: Some(1),
            pause: None,
            fade: None,
            start: Some(400),
            restart: None,
            end: None,
            loop_: None,
            volume: None,
            pan: None,
            pitch: None,
        });
    }
    for _ in 0..10 {
        engine.tick().unwrap();
        let snd = sound.lock().unwrap();
        let snap = snd.snapshot();
        assert!(
            snap.iter().any(|s| s.file.starts_with(b"bgm/op") && s.state.audible()),
            "bgm/op must be playing for this test: {snap:?}"
        );
        assert!(
            engine
                .render
                .last_frame
                .as_ref()
                .unwrap()
                .layers
                .iter()
                .all(|l| l.id.display() != ":/SUBTITLE"),
            "BGM bgm/op matched a movie subtitle track and spawned :/SUBTITLE"
        );
    }

    {
        let mut snd = sound.lock().unwrap();
        snd.apply_sound(&SoundCommand {
            id: b"VOICE_KAN".to_vec(),
            file: Some(b"voice/kan_coment.ogg".to_vec()),
            file_present: true,
            e: None,
            play: Some(1),
            pause: None,
            fade: None,
            start: Some(400),
            restart: None,
            end: None,
            loop_: None,
            volume: None,
            pan: None,
            pitch: None,
        });
    }
    let mut saw_voice_subtitle = false;
    for _ in 0..10 {
        engine.tick().unwrap();
        if engine
            .render
            .last_frame
            .as_ref()
            .unwrap()
            .layers
            .iter()
            .any(|l| l.id.display() == ":/SUBTITLE")
        {
            saw_voice_subtitle = true;
            break;
        }
    }
    assert!(
        saw_voice_subtitle,
        "staff commentary voice kan_coment should display its subtitle"
    );
    let _ = std::fs::remove_dir_all(&root);
}
