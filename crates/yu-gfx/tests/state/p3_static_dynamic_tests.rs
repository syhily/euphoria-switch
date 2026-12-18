use std::sync::Arc;
use yu_gfx::frame::Viewport;
use yu_gfx::layer::{CopyId, EngineValue, LayerId, LayerKind, SizeU32, TextureRef};
use yu_gfx::state::config::GfxConfig;
use yu_gfx::state::frame::TextureSampler;
use yu_gfx::state::node::FrozenVersion;
use yu_gfx::state::*;
use yu_gfx::table::ParamTable;
use yu_gfx::{error, path};
use yu_model::event::{ArgValue, Domain, VmEvent};
use yu_model::tables::YscmTable;
use yu_model::value::Value;
use yu_test_support::evidence;
use yu_test_support::evidence::{get, int, ints, nested_u8};

const CGACT_KEYWORDS: &str = "ID ID2 ID3 ID4 Z2 SET SET2 SETSTR X Y X2 Y2 SX SY FX FY FX2 FY2 FSX FSY SIZE SIZE2 SIZE3 SIZE4 SIZE5 ROTATION ROTATION2 SAIDO MEIDO SEPIA MERGE MERGE2 TRANSITION TRANSITION2 XOR AND TRIM RESIZE AKARUSA MONO VERTICAL HORIZONTAL MOSAIC BLUR BLUR2 BLUR3 BLUR4 DIFFUSION RASTER RASTER2 RASTER3 REVERSE RECTPAINT RECTPAINT2 RECTPAINT3 WHIRLPOOL BNO TEXT COPY COPY2 SWAP SWAP2 TEXCOPY";
const CG_KEYWORDS: &str = "ID E A X Y Z SX SY TSX TSY MIPMAP TEX DXBUF DXDRAW FX FY FBX FBY FRX FRY FRZ FCX FCY FSD FMD FQU FID F REMALLOC FILE RID MID MFILE T TID TA MODE CASH LINT LINT2";

fn table() -> ParamTable {
    let command = |name: &str, words: &str| {
        let params: Vec<&str> = words.split(' ').collect();
        yu_format::yscm::Command {
            name: name.into(),
            argc: params.len() as u8,
            args: params
                .iter()
                .map(|n| yu_format::yscm::Arg {
                    name: (*n).into(),
                    flag: u8::from(matches!(*n, "ID" | "FILE" | "RID" | "MID" | "TID")),
                    kind: 0,
                })
                .collect(),
        }
    };
    ParamTable::new(
        YscmTable::from_format(yu_format::yscm::CommandTable {
            version: 474,
            commands: vec![command("CG", CG_KEYWORDS), command("CGACT", CGACT_KEYWORDS)],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    )
}

fn state() -> GfxState {
    let mut state = GfxState::new(table(), GfxConfig::new(Viewport::new(16, 16)));
    state.set_asset_size(
        b"img",
        SizeU32 {
            width: 2,
            height: 2,
        },
    );
    state.set_asset_size(
        b"other",
        SizeU32 {
            width: 2,
            height: 2,
        },
    );
    state
}

#[test]
fn command_time_reads_load_an_asset_that_is_not_resident_yet() {
    let mut state = state();
    let id = LayerId::new(b":/W0/late".to_vec());
    state.create_image(
        &id,
        TextureRef::Asset(b"late.png".to_vec()),
        Some(SizeU32 {
            width: 2,
            height: 1,
        }),
    );
    assert!(state.layer_surface(&id).is_none());
    let loads = std::rc::Rc::new(std::cell::Cell::new(0));
    let counter = std::rc::Rc::clone(&loads);
    state.set_asset_loader(move |key| {
        assert_eq!(key, b"late.png");
        counter.set(counter.get() + 1);
        Some(std::rc::Rc::new(yu_gfx::surface::Texture {
            width: 2,
            height: 1,
            rgba: vec![1, 2, 3, 255, 4, 5, 6, 255],
        }))
    });
    let surface = state.layer_surface(&id).expect("loaded at the command");
    let yu_gfx::FrozenSurface::Asset(asset) = surface else {
        panic!("the loaded asset backs the surface");
    };
    assert_eq!(asset.pixels().rgba, [1, 2, 3, 255, 4, 5, 6, 255]);
    assert!(state.layer_surface(&id).is_some());
    assert_eq!(loads.get(), 1, "the second read finds it resident");
    let gone = LayerId::new(b":/W0/gone".to_vec());
    state.resident_assets.mark_missing(b"gone.png");
    state.create_image(&gone, TextureRef::Asset(b"gone.png".to_vec()), None);
    assert_eq!(
        state.layer_surface(&gone).expect("default surface").size(),
        SizeU32 {
            width: 1,
            height: 1
        }
    );
    assert_eq!(loads.get(), 1, "a missing file is not loaded");
}

#[test]
fn missing_asset_uses_engine_1x1_default_surface() {
    let mut state = state();
    let id = LayerId::new(b":/W0/missing".to_vec());
    state.resident_assets.mark_missing(b"missing");
    state.create_image(&id, TextureRef::Asset(b"missing".to_vec()), None);
    let surface = state
        .layer_surface(&id)
        .expect("missing asset fallback surface");
    assert_eq!(
        surface.size(),
        SizeU32 {
            width: 1,
            height: 1,
        }
    );
    assert_eq!(
        state.trace_layer_size(&id, &state.nodes[&id].layer),
        SizeU32 {
            width: 1,
            height: 1,
        }
    );
}

fn cginfo_table() -> ParamTable {
    let command = |name: &str, params: &[&str]| yu_format::yscm::Command {
        name: name.into(),
        argc: params.len() as u8,
        args: params
            .iter()
            .map(|n| yu_format::yscm::Arg {
                name: (*n).into(),
                flag: u8::from(matches!(*n, "ID" | "FILE")),
                kind: 0,
            })
            .collect(),
    };
    ParamTable::new(
        YscmTable::from_format(yu_format::yscm::CommandTable {
            version: 474,
            commands: vec![
                command("CG", &["ID", "FILE", "X", "Y"]),
                command(
                    "CGINFO",
                    &[
                        "ID", "IDNO", "LET", "SET", "SET2", "EXIST", "E", "A", "T", "TID", "TA",
                        "X", "Y", "Z", "MODE", "SX", "SY", "FX", "FY", "FBX", "FBY", "FEX", "FEY",
                        "FEZ", "TEX", "ONMOUSE", "ONMOUSE2", "ONMOUSE3", "COLOR", "TRIM", "LINT",
                        "LINT2",
                    ],
                ),
            ],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    )
}

#[test]
fn cginfo_on_a_missing_layer_answers_zero_for_every_field() {
    let table = cginfo_table();
    let state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
    let slot = |n: &str| {
        table
            .params("CGINFO")
            .unwrap()
            .iter()
            .position(|p| p.name == n)
            .unwrap() as u8
    };
    for field in [
        "EXIST", "E", "A", "T", "TID", "TA", "X", "Y", "Z", "MODE", "SX", "SY", "FX", "FY", "FBX",
        "FBY", "FEX", "FEY", "FEZ", "TEX", "ONMOUSE", "ONMOUSE2", "ONMOUSE3", "COLOR", "TRIM",
        "LINT", "LINT2",
    ] {
        let args = vec![
            ArgValue::new(slot("ID"), Value::Str(b":/W0/absent".to_vec())),
            ArgValue::new(slot(field), Value::Int(1)),
        ];
        let value = state.query_info_with("CGINFO", &args, None).unwrap();
        assert_eq!(value, Value::Int(0), "{field}");
    }
}

#[test]
fn cginfo_onmouse_of_a_hidden_transparent_layer_answers_its_own_pixel() {
    struct TopSampler;
    impl TextureSampler for TopSampler {
        fn size(&mut self, texture: &TextureRef) -> Option<SizeU32> {
            match texture {
                TextureRef::Asset(key) if key.as_slice() == b"top" => Some(SizeU32 {
                    width: 10,
                    height: 10,
                }),
                _ => Some(SizeU32 {
                    width: 10,
                    height: 10,
                }),
            }
        }
        fn sample(&mut self, texture: &TextureRef, _: i64, _: i64) -> Option<[u8; 4]> {
            match texture {
                TextureRef::Asset(key) if key.as_slice() == b"top" => Some([0, 0, 0, 0]),
                _ => Some([9, 9, 9, 255]),
            }
        }
    }
    let table = cginfo_table();
    let slot = |n: &str| {
        table
            .params("CGINFO")
            .unwrap()
            .iter()
            .position(|p| p.name == n)
            .unwrap() as u8
    };
    let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(100, 100)));
    let below = LayerId::new(b":/W0/below".to_vec());
    state.create_image(&below, TextureRef::SolidBlack1x1, None);
    {
        let layer = std::sync::Arc::make_mut(&mut state.nodes.get_mut(&below).unwrap().layer);
        layer.fill = Some([1, 2, 3, 255]);
        layer.z = 1;
        layer.kind = LayerKind::Image {
            size: Some(SizeU32 {
                width: 10,
                height: 10,
            }),
        };
    }
    let top = LayerId::new(b":/W0/top".to_vec());
    state.set_asset_size(
        b"top",
        SizeU32 {
            width: 10,
            height: 10,
        },
    );
    state.create_image(
        &top,
        TextureRef::Asset(b"top".to_vec()),
        Some(SizeU32 {
            width: 10,
            height: 10,
        }),
    );
    {
        let layer = std::sync::Arc::make_mut(&mut state.nodes.get_mut(&top).unwrap().layer);
        layer.visible = false;
        layer.z = 2;
    }
    state.set_pointer(0, 0);
    let args = vec![
        ArgValue::new(slot("ID"), Value::Str(b":/W0/top".to_vec())),
        ArgValue::new(slot("ONMOUSE"), Value::Int(1)),
    ];
    let value = state
        .query_info_with("CGINFO", &args, Some(&mut TopSampler))
        .unwrap();
    assert_eq!(value, Value::Int(0));
}

#[test]
fn cginfo_color_of_a_missing_asset_answers_the_default_gray() {
    struct SizeOnlySampler;
    impl TextureSampler for SizeOnlySampler {
        fn size(&mut self, _: &TextureRef) -> Option<SizeU32> {
            Some(SizeU32 {
                width: 1,
                height: 1,
            })
        }
        fn sample(&mut self, _: &TextureRef, _: i64, _: i64) -> Option<[u8; 4]> {
            None
        }
    }
    let table = cginfo_table();
    let slot = |n: &str| {
        table
            .params("CGINFO")
            .unwrap()
            .iter()
            .position(|p| p.name == n)
            .unwrap() as u8
    };
    let color = |state: &GfxState, sampler: Option<&mut dyn TextureSampler>| {
        let args = vec![
            ArgValue::new(slot("ID"), Value::Str(b":/W0/miss".to_vec())),
            ArgValue::new(slot("COLOR"), Value::Int(1)),
            ArgValue::new(slot("SET"), Value::Int(0)),
            ArgValue::new(slot("SET2"), Value::Int(0)),
        ];
        state.query_info_with("CGINFO", &args, sampler).unwrap()
    };
    let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
    let id = LayerId::new(b":/W0/miss".to_vec());
    state.resident_assets.mark_missing(b"missing.png");
    state.create_image(&id, TextureRef::Asset(b"missing.png".to_vec()), None);
    assert_eq!(
        color(&state, Some(&mut SizeOnlySampler)),
        Value::Int(0x808080)
    );
    let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
    let id = LayerId::new(b":/W0/miss".to_vec());
    state.create_image(&id, TextureRef::Asset(b"unfrozen.png".to_vec()), None);
    assert_eq!(
        color(&state, Some(&mut SizeOnlySampler)),
        Value::Int(0x808080)
    );
}

fn name(text: &str) -> std::rc::Rc<str> {
    std::rc::Rc::from(text)
}

fn cg(state: &mut GfxState, id: &[u8], params: &[(&str, EngineValue)]) {
    state.apply_cg_resolved(
        id,
        None,
        &params
            .iter()
            .map(|(k, v)| (name(k), v.clone(), false))
            .collect::<Vec<_>>(),
    );
}

fn layer_path(name: &str) -> LayerId {
    path::normalize(name.as_bytes(), None, false).path
}

fn has_diag(state: &GfxState, code: &str) -> bool {
    state.diagnostics().iter().any(|d| d.code == code)
}

#[test]
fn p3_cg_vectors_match_0474_handler() {
    let evidence = evidence!("p3_cg_vectors.flat.tsv");
    assert_eq!(
        int(get(&evidence, "creation.file_missing_z.ret")),
        4294967295
    );
    assert_eq!(
        ints(get(&evidence, "creation.file_missing_z.errors")),
        vec![100240]
    );
    assert_eq!(
        get(&evidence, "creation.file_missing_z.layer.exists"),
        "false"
    );
    assert_eq!(
        nested_u8(get(&evidence, "creation.empty_file.layer.pixels")),
        vec![128, 128, 128, 0]
    );
    assert_eq!(get(&evidence, "creation.empty_file.loader_calls"), "[]");
    assert_eq!(int(get(&evidence, "creation.empty_file.layer.w")), 1);
    assert_eq!(int(get(&evidence, "creation.empty_file.layer.h")), 1);
    assert_eq!(get(&evidence, "file_rebind.pending_preserved"), "true");
    for field in ["pending_e", "pending_e_flag", "pending_a", "pending_a_flag"] {
        assert_eq!(
            int(get(&evidence, &format!("file_rebind.before.{field}"))),
            int(get(&evidence, &format!("file_rebind.after.{field}"))),
            "{field}: FILE rebind preserves pending state"
        );
    }
    assert_eq!(get(&evidence, "rid.ret"), "0");
    assert_eq!(get(&evidence, "rid.same_image_object"), "true");
    assert_eq!(get(&evidence, "rid.same_buffer"), "true");
    assert_eq!(int(get(&evidence, "rid.a.refcount")), 2);
    assert_eq!(int(get(&evidence, "rid.b.refcount")), 2);
    for (op, pending) in [(0, 30), (1, 230), (2, 170), (3, 256), (4, 6)] {
        let base = format!("alpha_operators.operators.op_{op}");
        assert_eq!(int(get(&evidence, &format!("{base}.live_a"))), 200);
        assert_eq!(
            int(get(&evidence, &format!("{base}.pending_a"))),
            pending,
            "A operator {op}"
        );
    }
    assert_eq!(
        int(get(&evidence, "alpha_operators.divide_by_zero.pending_a")),
        200
    );
    assert_eq!(
        int(get(
            &evidence,
            "alpha_record_bytes.int_type0_assign.type_word"
        )),
        0
    );
    for (key, word, pending) in [
        ("int_type0_assign", "0", 30),
        ("int_type0_add", "256", 230),
        ("float_type2_assign", "2", 30),
    ] {
        let base = format!("alpha_record_bytes.{key}");
        assert_eq!(get(&evidence, &format!("{base}.type_word")), word, "{key}");
        assert_eq!(
            int(get(&evidence, &format!("{base}.pending_a"))),
            pending,
            "{key}"
        );
    }
    assert_eq!(
        int(get(&evidence, "mask_properties.mask_properties.t")),
        128
    );
    assert_eq!(
        int(get(&evidence, "mask_properties.mask_properties.ta")),
        64
    );
    assert_eq!(
        get(&evidence, "mask_properties.mask_properties.tid").trim_matches('"'),
        "M"
    );

    let mut st = state();
    cg(
        &mut st,
        b"A",
        &[
            ("FILE", EngineValue::Str(b"img".to_vec())),
            ("Z", EngineValue::Int(7)),
            ("E", EngineValue::Int(1)),
            ("A", EngineValue::Int(128)),
        ],
    );
    let a = layer_path("A");
    let layer = st.layer(&a).expect("FILE + Z creates the layer");
    assert_eq!(layer.texture, TextureRef::Asset(b"img".to_vec()));
    assert_eq!(layer.z, 7);
    assert_eq!(layer.alpha, 256);
    assert!(layer.pending_visible && layer.pending_visible_dirty);
    assert_eq!(layer.pending_alpha, 128);
    assert!(layer.pending_alpha_dirty);
    assert_eq!(
        st.asset_size(b"img"),
        Some(SizeU32 {
            width: 2,
            height: 2
        })
    );

    for extra in [
        vec![("A", EngineValue::Int(0))],
        vec![("A", EngineValue::Int(0)), ("Z", EngineValue::Int(1))],
        vec![("Z", EngineValue::Int(1))],
    ] {
        let mut st = state();
        cg(&mut st, b"missing", &extra);
        assert!(!st.nodes.contains_key(&layer_path("missing")));
    }

    let mut st = state();
    cg(
        &mut st,
        b"A",
        &[("FILE", EngineValue::Str(b"img".to_vec()))],
    );
    assert!(!st.nodes.contains_key(&layer_path("A")));
    assert!(has_diag(&st, error::code::IMAGE_Z_MISSING));

    let mut st = state();
    cg(
        &mut st,
        b"A",
        &[
            ("FILE", EngineValue::Str(b"img".to_vec())),
            ("Z", EngineValue::Int(1)),
            ("E", EngineValue::Int(1)),
            ("A", EngineValue::Int(128)),
        ],
    );
    cg(
        &mut st,
        b"A",
        &[
            ("FILE", EngineValue::Str(Vec::new())),
            ("Z", EngineValue::Int(1)),
            ("E", EngineValue::Int(1)),
        ],
    );
    let layer = st.layer(&layer_path("A")).expect("empty file layer");
    assert_eq!(layer.fill, Some([128, 128, 128, 0]));
    assert_eq!(
        layer.image_size(),
        Some(SizeU32 {
            width: 1,
            height: 1
        })
    );

    let mut st = state();
    cg(
        &mut st,
        b"A",
        &[
            ("FILE", EngineValue::Str(b"img".to_vec())),
            ("Z", EngineValue::Int(1)),
            ("E", EngineValue::Int(1)),
        ],
    );
    cg(
        &mut st,
        b"A",
        &[("E", EngineValue::Int(0)), ("A", EngineValue::Int(128))],
    );
    let before = st.layer(&layer_path("A")).unwrap().clone();
    cg(
        &mut st,
        b"A",
        &[("FILE", EngineValue::Str(b"other".to_vec()))],
    );
    let after = st.layer(&layer_path("A")).unwrap();
    assert_eq!(after.texture, TextureRef::Asset(b"other".to_vec()));
    assert_eq!(after.pending_visible, before.pending_visible);
    assert_eq!(after.pending_visible_dirty, before.pending_visible_dirty);
    assert_eq!(after.pending_alpha, before.pending_alpha);
    assert_eq!(after.pending_alpha_dirty, before.pending_alpha_dirty);
    assert_eq!(after.pending_visible, false);
    assert_eq!(after.pending_alpha, 128);

    let mut st = state();
    cg(
        &mut st,
        b"A",
        &[
            ("FILE", EngineValue::Str(b"img".to_vec())),
            ("Z", EngineValue::Int(1)),
            ("E", EngineValue::Int(1)),
        ],
    );
    cg(
        &mut st,
        b"B",
        &[
            ("RID", EngineValue::Str(b"A".to_vec())),
            ("Z", EngineValue::Int(2)),
            ("E", EngineValue::Int(1)),
        ],
    );
    assert!(!st.nodes.contains_key(&layer_path("B")));
    assert!(has_diag(&st, error::code::IMAGE_RID_UNSUPPORTED));

    let a_slot = table()
        .params("CG")
        .unwrap()
        .iter()
        .position(|p| p.name == "A")
        .unwrap() as u8;
    for (op, pending) in [(0, 30), (1, 230), (2, 170), (3, 256), (4, 6)] {
        let mut st = state();
        let a = layer_path("A");
        st.create_image(
            &a,
            TextureRef::SolidBlack1x1,
            Some(SizeU32 {
                width: 4,
                height: 4,
            }),
        );
        let layer = Arc::make_mut(&mut st.nodes.get_mut(&a).unwrap().layer);
        layer.alpha = 200;
        let mut arg = ArgValue::new(a_slot, Value::Int(if op == 2 { -30 } else { 30 }));
        arg.offset = matches!(op, 1 | 2);
        arg.compound = op;
        st.apply_cg_parts(b"A", None, &[arg], 1, None, None);
        assert_eq!(
            i64::from(st.nodes[&a].layer.pending_alpha),
            pending,
            "operator {op}"
        );
        assert_eq!(st.nodes[&a].layer.alpha, 200);
    }
    let mut st = state();
    let a = layer_path("A");
    st.create_image(
        &a,
        TextureRef::SolidBlack1x1,
        Some(SizeU32 {
            width: 4,
            height: 4,
        }),
    );
    Arc::make_mut(&mut st.nodes.get_mut(&a).unwrap().layer).alpha = 200;
    let mut arg = ArgValue::new(a_slot, Value::Int(0));
    arg.compound = 4;
    st.apply_cg_parts(b"A", None, &[arg], 1, None, None);
    assert_eq!(st.nodes[&a].layer.pending_alpha, 200);

    let mut st = state();
    let a = layer_path("A");
    st.create_image(
        &a,
        TextureRef::SolidBlack1x1,
        Some(SizeU32 {
            width: 4,
            height: 4,
        }),
    );
    Arc::make_mut(&mut st.nodes.get_mut(&a).unwrap().layer).alpha = 200;
    let arg = ArgValue::new(a_slot, Value::Float(30.7));
    st.apply_cg_parts(b"A", None, &[arg], 1, None, None);
    assert_eq!(st.nodes[&a].layer.pending_alpha, 30);

    let mut st = state();
    cg(
        &mut st,
        b"A",
        &[
            ("FILE", EngineValue::Str(b"img".to_vec())),
            ("Z", EngineValue::Int(1)),
            ("T", EngineValue::Int(128)),
            ("TID", EngineValue::Str(b"M".to_vec())),
            ("TA", EngineValue::Int(64)),
        ],
    );
    let t = st
        .nodes
        .get(&layer_path("A"))
        .unwrap()
        .layer
        .transition
        .as_ref()
        .expect("T/TID/TA create a transition");
    assert_eq!((t.t, t.ta), (128, 64));
    assert_eq!(t.tid_raw.as_deref(), Some(b"M".as_slice()));
}

fn parse_command(command: &str) -> Vec<(String, Value)> {
    command
        .split_whitespace()
        .map(|token| {
            let (key, value) = token.split_once('=').expect("KEY=value");
            let parsed = if matches!(key, "ID" | "ID2") {
                Value::Str(value.as_bytes().to_vec())
            } else {
                let n: i64 = value.parse().expect("integer command value");
                Value::Int(n)
            };
            (key.to_string(), parsed)
        })
        .collect()
}

fn setup_dispatch_state() -> (GfxState, LayerId, LayerId) {
    let mut st = state();
    let a = layer_path("A");
    let b = layer_path("B");
    let key: std::rc::Rc<[u8]> = std::rc::Rc::from(b"A".as_slice());
    let mut rgba = Vec::with_capacity(4 * 4 * 4);
    for i in 0..16u8 {
        rgba.extend_from_slice(&[30 + i, 20 + i, 10 + i, 40 + i]);
    }
    let pixels = std::rc::Rc::new(yu_gfx::surface::Texture {
        width: 4,
        height: 4,
        rgba,
    });
    let surface = yu_gfx::FrozenSurface::Asset(
        yu_gfx::FrozenAsset::from_pixels(key, std::rc::Rc::clone(&pixels)).expect("gradient asset"),
    );
    let initial = CopyId(st.next_copy());
    st.frozen_pixels.insert(
        initial,
        FrozenVersion {
            owner: a.clone(),
            surface,
            tinted_glyph: false,
        },
    );
    st.create_image(
        &a,
        TextureRef::Snapshot(initial),
        Some(SizeU32 {
            width: 4,
            height: 4,
        }),
    );
    st.create_image(
        &b,
        TextureRef::SolidBlack1x1,
        Some(SizeU32 {
            width: 4,
            height: 4,
        }),
    );
    Arc::make_mut(&mut st.nodes.get_mut(&b).unwrap().layer).fill = Some([50, 100, 200, 255]);
    (st, a, b)
}

fn bgra(mut rgba: Vec<u8>) -> Vec<u8> {
    for px in rgba.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    rgba
}

#[test]
fn empty_canvas_vectors_are_engine_job_0x65_on_both_builds() {
    use yu_test_support::evidence::{get, int, nested_u8};
    let sdk = evidence!("empty_canvas_flag_vectors.flat.tsv");
    let game = evidence!("empty_canvas_flag_vectors_game.flat.tsv");
    for (path, value) in &sdk {
        if !path.starts_with("aware_flag_") {
            assert_eq!(get(&game, path), value, "{path}");
        }
    }
    let diff = evidence!("empty_canvas_flag_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "identical_cases"), "3");
    assert_eq!(get(&diff, "differing_leaves"), "2");
    assert_eq!(get(&diff, "leaves.0.path"), "\"aware_flag_a256.pixels\"");
    assert_eq!(get(&diff, "leaves.1.path"), "\"aware_flag_a128.pixels\"");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(get(&diff, "twins.cg"), get(&check, "handlers.1.game"));
    for (case, alpha, rest) in [
        ("engine_flag_a256", 256, [0, 0, 0, 255]),
        ("engine_flag_a128", 128, [0, 128, 0, 255]),
    ] {
        let base = format!("{case}.");
        assert_eq!(
            int(get(&sdk, &format!("{base}flag7e"))),
            0,
            "{case}: flag clear"
        );
        assert_eq!(nested_u8(get(&sdk, &format!("{base}canvas_wh"))), [2, 2]);
        assert_eq!(
            nested_u8(get(&sdk, &format!("{base}canvas_0_0"))),
            [128, 128, 128, 0]
        );
        assert_eq!(
            nested_u8(get(&sdk, &format!("{base}canvas_other"))),
            [0, 0, 0, 255]
        );
        let jobs = get(&sdk, &format!("{base}jobs"));
        assert!(
            jobs.contains(&format!("[\"0x65\",0,{alpha},\"L\"]")),
            "{case}: {jobs}"
        );
        let pixels = nested_u8(get(&sdk, &format!("{base}pixels")));
        let want = if alpha == 256 {
            [128, 128, 128, 0]
        } else {
            [64, 192, 64, 128]
        };
        assert_eq!(pixels[0..4], want, "{case}: pixel (0,0)");
        assert_eq!(pixels[4..8], rest, "{case}: pixel (1,0)");
    }
    assert!(get(&sdk, "aware_flag_a256.jobs").contains("\"0x67\""));
    assert_eq!(
        nested_u8(get(&sdk, "aware_flag_a256.pixels"))[0..4],
        [0, 254, 0, 254]
    );
    assert_eq!(
        nested_u8(get(&game, "aware_flag_a256.pixels"))[0..4],
        [0, 255, 0, 255]
    );
}

fn expected_case_action(case: &str) -> &'static str {
    match case {
        "akarusa" => "AKARUSA",
        "blur" => "BLUR",
        "blur2" => "BLUR2",
        "blur3" => "BLUR3",
        "blur4" => "BLUR4",
        "diffusion" => "DIFFUSION",
        "horizontal" => "HORIZONTAL",
        "meido" => "MEIDO",
        "mono" => "MONO",
        "mosaic" => "MOSAIC",
        "raster" => "RASTER",
        "raster2" => "RASTER2",
        "raster3" => "RASTER3",
        "reverse" => "REVERSE",
        "saido" => "SAIDO",
        "vertical" => "VERTICAL",
        "sepia" => "SEPIA",
        "whirlpool" => "WHIRLPOOL",
        "rectpaint" => "RECTPAINT",
        "rectpaint2" => "RECTPAINT2",
        "rectpaint3" => "RECTPAINT3",
        "copy2" | "copy2_region" | "copy2_region_4x2" => "COPY2",
        "copy" => "COPY",
        "alloc_4x2" | "alloc_2x4" => "AKARUSA",
        other => panic!("unknown dispatcher case {other}"),
    }
}

fn expected_dispatch_op(case: &str) -> i64 {
    match case {
        "akarusa" => 1,
        "blur" => 2,
        "blur2" => 3,
        "blur3" => 4,
        "blur4" => 5,
        "diffusion" => 8,
        "horizontal" => 9,
        "meido" => 10,
        "mono" => 0x11,
        "mosaic" => 0x12,
        "raster" => 0x13,
        "raster2" => 0x14,
        "raster3" => 0x15,
        "reverse" => 0x19,
        "saido" => 0x1b,
        "vertical" => 0x23,
        "sepia" => 0x24,
        "whirlpool" => 0x25,
        "rectpaint" | "rectpaint2" | "rectpaint3" => 0x16,
        "copy2" | "copy2_region" | "copy2_region_4x2" => 7,
        "copy" => 6,
        "alloc_4x2" | "alloc_2x4" => 1,
        other => panic!("unknown dispatcher case {other}"),
    }
}

#[test]
fn p3_dispatcher_vectors_match_0474_dispatcher() {
    let evidence = evidence!("p3_dispatcher_vectors.flat.tsv");
    let cases: std::collections::BTreeSet<String> = evidence
        .iter()
        .filter_map(|(path, _)| path.split_once('.'))
        .map(|(name, _)| name.to_string())
        .collect();
    assert_eq!(cases.len(), 27);
    let slots: std::collections::BTreeMap<&str, u8> = CGACT_KEYWORDS
        .split(' ')
        .enumerate()
        .map(|(i, s)| (s, i as u8))
        .collect();
    let mut in_place = 0;
    let mut replaced = 0;
    for case in &cases {
        let base = case.as_str();
        assert_eq!(int(get(&evidence, &format!("{base}.ret"))), 0, "{case}");
        assert_eq!(get(&evidence, &format!("{base}.errors")), "[]", "{case}");
        assert_eq!(
            int(get(&evidence, &format!("{base}.dispatch.op"))),
            expected_dispatch_op(case),
            "{case}: dispatcher op"
        );
        let command = get(&evidence, &format!("{base}.command"))
            .trim_matches('"')
            .to_string();
        let args = parse_command(&command);
        let kw = expected_case_action(case);
        assert!(args.iter().any(|(k, _)| k == kw), "{case}: {command}");
        if kw.starts_with("RECTPAINT") {
            let mode = match kw {
                "RECTPAINT" => 1,
                "RECTPAINT2" => 2,
                _ => 3,
            };
            assert_eq!(
                int(get(&evidence, &format!("{base}.dispatch.mode"))),
                mode,
                "{case}: rectpaint mode"
            );
        }
        let flag = int(get(&evidence, &format!("{base}.dispatch.flag")));
        let target = get(&evidence, &format!("{base}.target")).trim_matches('"');
        let source = get(&evidence, &format!("{base}.source")).trim_matches('"');
        if matches!(kw, "COPY" | "COPY2") {
            assert_eq!(flag, 1, "{case}: ID2 present");
            assert_eq!(source, "A");
            assert_eq!(target, "B");
        } else {
            assert_eq!(flag, 0, "{case}: self path");
            assert_eq!(source, "null");
            assert_eq!(target, "A");
        }
        let is_in_place = matches!(kw, "MONO" | "RECTPAINT" | "RECTPAINT2" | "RECTPAINT3");
        if is_in_place {
            in_place += 1;
            assert_eq!(get(&evidence, &format!("{base}.in_place")), "true");
            assert_eq!(get(&evidence, &format!("{base}.allocation_sizes")), "[]");
            assert_eq!(get(&evidence, &format!("{base}.old_buffer_freed")), "false");
            assert_eq!(get(&evidence, &format!("{base}.buffer_replaced")), "false");
            assert_eq!(
                get(&evidence, &format!("{base}.published_new_buffer")),
                "false"
            );
            assert_ne!(
                get(&evidence, &format!("{base}.before.pixels")),
                get(&evidence, &format!("{base}.after.pixels")),
                "{case}: in-place write changes pixels"
            );
        } else {
            replaced += 1;
            let sizes = ints(get(&evidence, &format!("{base}.allocation_sizes")));
            assert!(!sizes.is_empty(), "{case}: allocation");
            let w = int(get(&evidence, &format!("{base}.after.w")));
            let h = int(get(&evidence, &format!("{base}.after.h")));
            assert_eq!(sizes[0], 4 * w * h + 4 * w + 4, "{case}: allocation size");
            assert_eq!(get(&evidence, &format!("{base}.in_place")), "false");
            assert_eq!(get(&evidence, &format!("{base}.buffer_replaced")), "true");
            assert_eq!(get(&evidence, &format!("{base}.old_buffer_freed")), "true");
            assert_eq!(
                get(&evidence, &format!("{base}.published_new_buffer")),
                "true"
            );
            assert_eq!(
                get(&evidence, &format!("{base}.after.mask")).trim_matches('"'),
                if kw == "COPY2" { "B_mask" } else { "A_mask" },
                "{case}: mask"
            );
            assert_eq!(
                get(&evidence, &format!("{base}.after.fname")).trim_matches('"'),
                if kw == "COPY2" { "B_fname" } else { "A_fname" },
                "{case}: file name"
            );
            if source != "null" {
                let source_pixels =
                    nested_u8(get(&evidence, &format!("{base}.source_after.pixels")));
                let target_pixels = nested_u8(get(&evidence, &format!("{base}.after.pixels")));
                if case.starts_with("copy2_region") {
                    let w = int(get(&evidence, &format!("{base}.after.w")));
                    let h = int(get(&evidence, &format!("{base}.after.h")));
                    assert_eq!(target_pixels.len(), (w * h * 4) as usize);
                    assert_eq!(source_pixels.len(), 64);
                    assert_eq!(int(get(&evidence, &format!("{base}.source_after.w"))), 4);
                } else {
                    assert_eq!(target_pixels, source_pixels, "{case}: source retained");
                }
                assert_eq!(
                    int(get(&evidence, &format!("{base}.source_after.w"))),
                    4,
                    "{case}"
                );
                assert_eq!(
                    int(get(&evidence, &format!("{base}.after.h"))),
                    if case.starts_with("copy2_region") {
                        2
                    } else {
                        4
                    },
                    "{case}"
                );
            }
        }

        let (mut st, a, b) = setup_dispatch_state();
        let call_args: Vec<ArgValue> = args
            .iter()
            .map(|(key, value)| {
                let slot = *slots.get(key.as_str()).expect("CGACT keyword");
                ArgValue::new(slot, value.clone())
            })
            .collect();
        st.consume_events(&[VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CGACT".into(),
            args: call_args,
            script: None,
            pc: None,
        }]);
        if matches!(kw, "COPY" | "COPY2") {
            let actual = st
                .layer_surface(&b)
                .unwrap_or_else(|| panic!("{case}: missing COPY target surface"))
                .to_texture();
            assert_eq!(
                (actual.width, actual.height),
                (
                    int(get(&evidence, &format!("{case}.after.w"))) as u32,
                    int(get(&evidence, &format!("{case}.after.h"))) as u32
                ),
                "{case}: COPY target size"
            );
            assert_eq!(
                bgra(actual.rgba),
                nested_u8(get(&evidence, &format!("{case}.after.pixels"))),
                "{case}: COPY target pixels"
            );
            let source = st
                .layer_surface(&a)
                .expect("COPY source surface")
                .to_texture();
            assert_eq!(
                bgra(source.rgba),
                nested_u8(get(&evidence, &format!("{case}.source_after.pixels"))),
                "{case}: COPY source preserved"
            );
            assert_eq!(
                (source.width, source.height),
                (
                    int(get(&evidence, &format!("{case}.source_after.w"))) as u32,
                    int(get(&evidence, &format!("{case}.source_after.h"))) as u32
                ),
                "{case}: COPY source size"
            );
        } else if let Some(op) = st.image_log.last().filter(|op| {
            op.action.name() == kw.to_ascii_lowercase()
                && op.source == a
                && op.target.as_ref() == Some(&a)
        }) {
            let _ = op;
        } else {
            let actual = st
                .layer_surface(&a)
                .unwrap_or_else(|| panic!("{case}: missing target surface"))
                .to_texture();
            let expected_w = int(get(&evidence, &format!("{case}.after.w"))) as u32;
            let expected_h = int(get(&evidence, &format!("{case}.after.h"))) as u32;
            assert_eq!(
                (actual.width, actual.height),
                (expected_w, expected_h),
                "{case}: target size"
            );
            let expected = nested_u8(get(&evidence, &format!("{case}.after.pixels")));
            assert_eq!(bgra(actual.rgba), expected, "{case}: target pixels ({kw})");
        }
    }
    assert_eq!(in_place, 4);
    assert_eq!(replaced, 23);
}

#[test]
fn p3_dispatcher_vectors_are_identical_on_the_game_build() {
    let sdk = evidence!("p3_dispatcher_vectors.flat.tsv");
    let game = evidence!("p3_dispatcher_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("p3_dispatcher_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "27");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(
        get(&diff, "twins.dispatcher"),
        get(&check, "code.dispatcher.generated")
    );
    assert_eq!(
        get(&diff, "twins.rectpaint"),
        get(&check, "code.rectpaint.generated")
    );
}

#[test]
fn p3_cg_vectors_are_identical_on_the_game_build() {
    let sdk = evidence!("p3_cg_vectors.flat.tsv");
    let game = evidence!("p3_cg_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("p3_cg_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "6");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(
        get(&diff, "twins.cg"),
        get(&check, "compositor_code.CG_HANDLER.generated")
    );
    assert_eq!(
        get(&diff, "twins.lookup"),
        get(&check, "code.lookup.generated")
    );
}
