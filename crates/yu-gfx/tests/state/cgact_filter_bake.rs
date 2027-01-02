use std::rc::Rc;

use yu_format::json::Value as JValue;
use yu_gfx::Pixels;
use yu_gfx::frame::Viewport;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::SizeU32;
use yu_gfx::layer::TextureRef;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::surface::Texture;
use yu_gfx::table::ParamTable;
use yu_model::event::ArgValue;
use yu_model::event::Domain;
use yu_model::event::VmEvent;
use yu_model::tables::YscmTable;
use yu_model::value::Value;

const KW_NAMES: [&str; 63] = [
    "ID",
    "ID2",
    "ID3",
    "ID4",
    "Z2",
    "SET",
    "SET2",
    "SETSTR",
    "X",
    "Y",
    "X2",
    "Y2",
    "SX",
    "SY",
    "FX",
    "FY",
    "FX2",
    "FY2",
    "FSX",
    "FSY",
    "SIZE",
    "SIZE2",
    "SIZE3",
    "SIZE4",
    "SIZE5",
    "ROTATION",
    "ROTATION2",
    "SAIDO",
    "MEIDO",
    "SEPIA",
    "MERGE",
    "MERGE2",
    "TRANSITION",
    "TRANSITION2",
    "XOR",
    "AND",
    "TRIM",
    "RESIZE",
    "AKARUSA",
    "MONO",
    "VERTICAL",
    "HORIZONTAL",
    "MOSAIC",
    "BLUR",
    "BLUR2",
    "BLUR3",
    "BLUR4",
    "DIFFUSION",
    "RASTER",
    "RASTER2",
    "RASTER3",
    "REVERSE",
    "RECTPAINT",
    "RECTPAINT2",
    "RECTPAINT3",
    "WHIRLPOOL",
    "BNO",
    "TEXT",
    "COPY",
    "COPY2",
    "SWAP",
    "SWAP2",
    "TEXCOPY",
];

fn full_table() -> ParamTable {
    ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: vec![yu_format::script::yscm::Command {
                name: "CGACT".into(),
                argc: KW_NAMES.len() as u8,
                args: KW_NAMES
                    .iter()
                    .enumerate()
                    .map(|(i, n)| yu_format::script::yscm::Arg {
                        name: (*n).into(),
                        flag: u8::from(matches!(i, 0..=3 | 7)),
                        kind: 0,
                    })
                    .collect(),
            }],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    )
}

fn source_bgra() -> Vec<[u8; 4]> {
    let mut out = Vec::new();
    for y in 0..4i64 {
        for x in 0..5i64 {
            out.push([
                (10 + 7 * x + 3 * y) as u8,
                (30 + 5 * x + 11 * y) as u8,
                (50 + 13 * x + 2 * y) as u8,
                (40 + 13 * x + 17 * y) as u8,
            ]);
        }
    }
    out
}

fn bgra_list_to_rgba_tex(bgra: &[[u8; 4]], w: u32, h: u32) -> Texture {
    let mut rgba = Vec::with_capacity(bgra.len() * 4);
    for p in bgra {
        rgba.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
    }
    Texture {
        width: w,
        height: h,
        rgba,
    }
}

thread_local! { static ASSET_KEEPALIVE: std::cell::RefCell<Vec<Pixels>> = const { std::cell::RefCell::new(Vec::new()) }; }

fn publish_layer(
    state: &mut GfxState,
    assets: &yu_gfx::ResidentAssets,
    name: &str,
    tex: &Texture,
    flag7e: bool,
) -> LayerId {
    let id = LayerId::new(format!(":/W0/{name}").into_bytes());
    let key: Rc<[u8]> = Rc::from(format!("{name}.png").into_bytes());
    let tex_rc = Pixels::new(Texture {
        width: tex.width,
        height: tex.height,
        rgba: tex.rgba.clone(),
    });
    assets.publish(key.clone(), &tex_rc);
    ASSET_KEEPALIVE.with(|k| k.borrow_mut().push(tex_rc));
    assets.set_alpha_channel(key.clone(), false);
    state.assets.set_resident_assets(assets.clone());
    state.create_image(
        &id,
        TextureRef::Asset(std::sync::Arc::from(&key[..])),
        Some(SizeU32 {
            width: tex.width,
            height: tex.height,
        }),
    );
    let node = state.tree.nodes.get_mut(&id).unwrap();
    let layer = Rc::make_mut(&mut node.layer);
    layer.z = 10;
    layer.alpha_aware = flag7e;
    id
}

fn run_case(
    kw_id: u8,
    set: Option<i64>,
    region: Option<(i64, i64, i64, i64)>,
    id2: bool,
    source_flag: bool,
    init_b_flag: bool,
) -> (GfxState, LayerId, Option<LayerId>) {
    let mut state = GfxState::new(full_table(), GfxConfig::new(Viewport::new(64, 64)));
    let assets = yu_gfx::ResidentAssets::default();
    let a_tex = bgra_list_to_rgba_tex(&source_bgra(), 5, 4);
    let a_id = publish_layer(&mut state, &assets, "A", &a_tex, source_flag);
    let b_id = if id2 {
        let b_bgra = vec![[9u8, 19, 29, 39]; 16];
        Some(publish_layer(
            &mut state,
            &assets,
            "B",
            &bgra_list_to_rgba_tex(&b_bgra, 4, 4),
            init_b_flag,
        ))
    } else {
        None
    };
    let mut args = vec![ArgValue::new(0, Value::Str(b"A".to_vec()))];
    if id2 {
        args.push(ArgValue::new(1, Value::Str(b"B".to_vec())));
    }
    if let Some(sv) = set {
        args.push(ArgValue::new(5, Value::Int(sv)));
    }
    if let Some((x, y, x2, y2)) = region {
        args.push(ArgValue::new(8, Value::Int(x)));
        args.push(ArgValue::new(9, Value::Int(y)));
        args.push(ArgValue::new(10, Value::Int(x2)));
        args.push(ArgValue::new(11, Value::Int(y2)));
    }
    args.push(ArgValue::new(kw_id, Value::Int(1)));
    state.on_event(&VmEvent::DomainCall {
        frame: 1,
        domain: Domain::Graphics,
        name: "CGACT".into(),
        args,
        script: None,
        pc: None,
    });
    (state, a_id, b_id)
}

fn survey_params(kw: &str) -> (u8, Option<i64>) {
    match kw {
        "SAIDO" => (27, Some(200)),
        "MEIDO" => (28, Some(0x806040)),
        "SEPIA" => (29, Some(128)),
        "MERGE" => (30, None),
        "MERGE2" => (31, None),
        "TRIM" => (36, Some(1)),
        "RESIZE" => (37, None),
        "AKARUSA" => (38, Some(150)),
        "MONO" => (39, Some(128)),
        "VERTICAL" => (40, Some(1)),
        "HORIZONTAL" => (41, Some(1)),
        "MOSAIC" => (42, Some(2)),
        "BLUR" => (43, Some(2)),
        "BLUR2" => (44, Some(2)),
        "BLUR3" => (45, Some(2)),
        "BLUR4" => (46, Some(2)),
        "RASTER" => (48, Some(2)),
        "RASTER2" => (49, Some(2)),
        "RASTER3" => (50, Some(2)),
        "REVERSE" => (51, None),
        "RECTPAINT" => (52, Some(0x11223344)),
        "RECTPAINT2" => (53, Some(0x80)),
        "RECTPAINT3" => (54, Some(0x11223380)),
        _ => panic!("unknown kw {kw}"),
    }
}

fn layer_tex(state: &GfxState, id: &LayerId) -> Texture {
    match &state.tree.nodes[id].layer.texture {
        TextureRef::Snapshot(cid) => state.surfaces.frozen_surface(*cid).unwrap().to_texture(),
        TextureRef::Asset(_) => {
            if id.display().ends_with("/B") {
                let bgra = vec![[9u8, 19, 29, 39]; 16];
                bgra_list_to_rgba_tex(&bgra, 4, 4)
            } else {
                bgra_list_to_rgba_tex(&source_bgra(), 5, 4)
            }
        }
        other => panic!("unexpected layer texture {other:?}"),
    }
}

fn assert_bgra_matches(tag: &str, tex: &Texture, exp_bgra: &[Vec<u8>], mask: &[JValue], compare_mask: bool) -> usize {
    assert_eq!(tex.rgba.len(), exp_bgra.len() * 4, "{tag}: rgba length");
    let mut checked = 0;
    for (i, m_val) in mask.iter().enumerate() {
        let m = m_val.as_array().unwrap();
        for bgra_ch in 0..4 {
            if !compare_mask || m[bgra_ch].as_u64() == Some(1) {
                let rgba_ch = [2, 1, 0, 3][bgra_ch];
                let exp = exp_bgra[i][bgra_ch];
                assert_eq!(tex.rgba[i * 4 + rgba_ch], exp, "{tag}: pixel {i} bgra_ch {bgra_ch}");
                checked += 1;
            }
        }
    }
    checked
}

fn expected_pixels_and_mask(val: &JValue, name: &str) -> (Vec<Vec<u8>>, Vec<JValue>) {
    let px = val
        .get("layers")
        .unwrap()
        .get(name)
        .unwrap()
        .get("pixels")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            p.as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_u64().unwrap() as u8)
                .collect()
        })
        .collect();
    let mask = val
        .get("pixel_mask")
        .unwrap()
        .get(name)
        .unwrap()
        .as_array()
        .unwrap()
        .to_vec();
    (px, mask.to_vec())
}

#[test]
fn cgact_survey_gfx_state_bake_matches_engine_pixels_and_flags() {
    let raw = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../reverse/evidence/cgact_subregion_survey.json"
    ));
    let root = yu_format::json::parse(raw).unwrap();
    let cases = root.get("cases").unwrap().as_object().unwrap();
    let src_bgra = source_bgra();

    let mut baked_exact_cases = 0usize;
    let mut bake_bytes = 0usize;

    for (key, val) in cases {
        let kw = key.split('.').next().unwrap();
        let is_sub = key.contains(".sub.");
        let id2 = key.ends_with("id2_1");
        let region = if is_sub { Some((1, 1, 2, 2)) } else { None };
        let (kw_id, set) = survey_params(kw);

        let (state, a_id, b_id) = run_case(kw_id, set, region, id2, false, false);
        assert!(
            state.diag.diagnostics().is_empty(),
            "{key}: unexpected diagnostics {:?}",
            state.diag.diagnostics()
        );

        let a_tex = layer_tex(&state, &a_id);
        if id2 {
            let exp_a: Vec<Vec<u8>> = src_bgra.iter().map(|p| p.to_vec()).collect();
            let ones = vec![JValue::Array(vec![JValue::Number(1.0); 4]); 20];
            assert_bgra_matches(&format!("{key} srcA"), &a_tex, &exp_a, &ones, false);
        }

        let tgt_id = if id2 { b_id.unwrap() } else { a_id };
        let tinfo = val.get("layers").unwrap().get(if id2 { "B" } else { "A" }).unwrap();
        let tw = tinfo.get("w").unwrap().as_u64().unwrap() as u32;
        let th = tinfo.get("h").unwrap().as_u64().unwrap() as u32;
        assert_eq!(
            state.tree.nodes[&tgt_id].layer.image_size().map(|s| i64::from(s.width)),
            Some(i64::from(tw)),
            "{key} surface width"
        );
        assert_eq!(
            state.tree.nodes[&tgt_id]
                .layer
                .image_size()
                .map(|s| i64::from(s.height)),
            Some(i64::from(th)),
            "{key} surface height"
        );
        assert_eq!(
            state.tree.nodes[&tgt_id].layer.alpha_aware,
            val.get("flag7e")
                .unwrap()
                .get(if id2 { "B" } else { "A" })
                .unwrap()
                .as_u64()
                == Some(1),
            "{key} target alpha_aware"
        );

        let baked_now = if kw.starts_with("BLUR") || kw == "RESIZE" || kw.starts_with("MERGE") {
            false
        } else {
            let tgt_tex_ref = &state.tree.nodes[&tgt_id].layer.texture;
            matches!(tgt_tex_ref, TextureRef::Snapshot(_))
        };

        if baked_now {
            let tgt_tex = layer_tex(&state, &tgt_id);
            assert_eq!((tgt_tex.width, tgt_tex.height), (tw, th), "{key} texture dims");
            let (exp_px, mask) = expected_pixels_and_mask(val, if id2 { "B" } else { "A" });
            baked_exact_cases += 1;
            bake_bytes += assert_bgra_matches(key, &tgt_tex, &exp_px, &mask, true);
        } else if !kw.starts_with("BLUR") {
            assert_eq!(
                state.tree.nodes[&tgt_id]
                    .layer
                    .image_size()
                    .map(|s| (s.width, s.height)),
                Some((tw, th)),
                "{key} logical dims"
            );
        }
    }

    assert_eq!(baked_exact_cases, 62, "exact baked cases");
    assert_eq!(bake_bytes, 3_680, "verified baked bytes");

    let rejected = root.get("rejected_cases").unwrap().as_object().unwrap();
    for (key, val) in rejected {
        let kw = key.split('.').next().unwrap();
        let is_sub = key.contains(".sub.");
        let id2 = key.ends_with("id2_1");
        let region = if is_sub { Some((1, 1, 2, 2)) } else { None };
        let (kw_id, set) = survey_params(kw);
        let (state, a_id, b_id) = run_case(kw_id, set, region, id2, false, false);
        assert!(
            !state.diag.diagnostics().is_empty(),
            "{key}: rejected op must emit a diagnostic"
        );
        let a_tex = layer_tex(&state, &a_id);
        for (i, p) in src_bgra.iter().enumerate() {
            assert_eq!(
                &a_tex.rgba[i * 4..i * 4 + 4],
                &[p[2], p[1], p[0], p[3]],
                "{key}: source A unchanged"
            );
        }
        if let Some(b_id) = b_id {
            let b_tex = state.layer_surface(&b_id).unwrap().to_texture();
            for px in b_tex.rgba.chunks_exact(4) {
                assert_eq!(px, &[29, 19, 9, 39], "{key}: target B unchanged");
            }
        }
        assert_eq!(val.get("ret").and_then(|v| v.as_f64()).map(|v| v as i64), Some(-1));
    }
}

#[test]
fn cgact_frontend_set_ranges_and_flags_match_recorded_probes() {
    let range_ev = yu_test_support::evidence_json!("p0_arg_range_vectors.json");
    let a257 = range_ev.get("cg").unwrap().get("range").unwrap().get("A=257").unwrap();
    assert_eq!(
        a257.get("errors").unwrap().as_array().unwrap()[0].as_str(),
        Some("0x18a88")
    );
    let z_neg = range_ev.get("cg").unwrap().get("range").unwrap().get("Z=-5").unwrap();
    assert_eq!(
        z_neg.get("errors").unwrap().as_array().unwrap()[0].as_str(),
        Some("0x18a92")
    );
    let src_bgra = source_bgra();
    for (kw, kw_id) in [
        ("SAIDO", 27),
        ("AKARUSA", 38),
        ("MONO", 39),
        ("MOSAIC", 42),
        ("BLUR", 43),
        ("BLUR2", 44),
        ("BLUR3", 45),
        ("BLUR4", 46),
    ] {
        for bad in [-1, 257] {
            let (state, a_id, _) = run_case(kw_id, Some(bad), None, false, false, false);
            assert!(!state.diag.diagnostics().is_empty(), "{kw} SET={bad} must be rejected");
            let t = layer_tex(&state, &a_id);
            for (i, p) in src_bgra.iter().enumerate() {
                assert_eq!(
                    &t.rgba[i * 4..i * 4 + 4],
                    &[p[2], p[1], p[0], p[3]],
                    "{kw} SET={bad} layer untouched"
                );
            }
        }
        for good in [0, 256] {
            let (state, _, _) = run_case(kw_id, Some(good), None, false, false, false);
            assert!(
                state.diag.diagnostics().is_empty(),
                "{kw} SET={good} must be accepted: {:?}",
                state.diag.diagnostics()
            );
        }
    }
    for (kw, kw_id, lo, hi) in [
        ("VERTICAL", 40, 0, 1),
        ("HORIZONTAL", 41, 0, 1),
        ("REVERSE", 51, 0, 1),
        ("TRIM", 36, 0, 15),
    ] {
        for bad in [-1, hi + 1] {
            let (state, _, _) = run_case(kw_id, Some(bad), None, false, false, false);
            assert!(!state.diag.diagnostics().is_empty(), "{kw} SET={bad} rejected");
        }
        for good in [lo, hi] {
            let (state, _, _) = run_case(kw_id, Some(good), None, false, false, false);
            assert!(state.diag.diagnostics().is_empty(), "{kw} SET={good} accepted");
        }
    }
    for sv in [-1i64, 0, 0x1000000] {
        let (state, _, _) = run_case(28, Some(sv), None, false, false, false);
        if !(0..=0xffffff).contains(&sv) {
            assert!(!state.diag.diagnostics().is_empty(), "MEIDO SET={sv} rejected");
        } else {
            assert!(state.diag.diagnostics().is_empty(), "MEIDO SET={sv} accepted");
        }
    }

    let (s, a_id, _) = run_case(54, Some(0x112233ff), Some((1, 1, 2, 2)), false, false, false);
    assert!(
        s.tree.nodes[&a_id].layer.alpha_aware,
        "RECTPAINT3 partial region with b3=255 sets flag7e=1"
    );

    let (s, a_id, _) = run_case(53, Some(255), None, false, true, false);
    assert!(
        !s.tree.nodes[&a_id].layer.alpha_aware,
        "RECTPAINT2 whole region with alpha=255 clears flag7e"
    );

    let (s, a_id, b_id) = run_case(28, Some(0x806040), Some((1, 1, 2, 2)), true, true, false);
    assert!(s.tree.nodes[&a_id].layer.alpha_aware, "MEIDO ID2 leaves source flag7e");
    assert!(
        s.tree.nodes[&b_id.unwrap()].layer.alpha_aware,
        "MEIDO ID2 propagates source flag7e to target"
    );
}
