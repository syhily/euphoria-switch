use yu_gfx::frame::Viewport;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::LayerKind;
use yu_gfx::layer::SizeU32;
use yu_gfx::layer::TextureRef;
use yu_gfx::state::GfxState;
use yu_gfx::state::config::GfxConfig;
use yu_gfx::state::frame::TextureSampler;
use yu_gfx::table::ParamTable;
use yu_model::event::ArgValue;
use yu_model::tables::YscmTable;
use yu_model::value::Value;

use crate::p3_support::state;

#[test]
fn command_time_reads_load_an_asset_that_is_not_resident_yet() {
    let mut state = state();
    let id = LayerId::new(b":/W0/late");
    state.create_image(
        &id,
        TextureRef::Asset(std::sync::Arc::from(&b"late.png"[..])),
        Some(SizeU32 { width: 2, height: 1 }),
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
    let gone = LayerId::new(b":/W0/gone");
    state.resident_assets.mark_missing(b"gone.png");
    state.create_image(&gone, TextureRef::Asset(std::sync::Arc::from(&b"gone.png"[..])), None);
    assert_eq!(
        state.layer_surface(&gone).expect("default surface").size(),
        SizeU32 { width: 1, height: 1 }
    );
    assert_eq!(loads.get(), 1, "a missing file is not loaded");
}

#[test]
fn missing_asset_uses_engine_1x1_default_surface() {
    let mut state = state();
    let id = LayerId::new(b":/W0/missing");
    state.resident_assets.mark_missing(b"missing");
    state.create_image(&id, TextureRef::Asset(std::sync::Arc::from(&b"missing"[..])), None);
    let surface = state.layer_surface(&id).expect("missing asset fallback surface");
    assert_eq!(surface.size(), SizeU32 { width: 1, height: 1 });
    assert_eq!(
        state.effective_layer_size(&id, &state.nodes[&id].layer),
        SizeU32 { width: 1, height: 1 }
    );
}

fn cginfo_table() -> ParamTable {
    let command = |name: &str, params: &[&str]| yu_format::script::yscm::Command {
        name: name.into(),
        argc: params.len() as u8,
        args: params
            .iter()
            .map(|n| yu_format::script::yscm::Arg {
                name: (*n).into(),
                flag: u8::from(matches!(*n, "ID" | "FILE")),
                kind: 0,
            })
            .collect(),
    };
    ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: vec![
                command("CG", &["ID", "FILE", "X", "Y"]),
                command(
                    "CGINFO",
                    &[
                        "ID", "IDNO", "LET", "SET", "SET2", "EXIST", "E", "A", "T", "TID", "TA", "X", "Y", "Z", "MODE",
                        "SX", "SY", "FX", "FY", "FBX", "FBY", "FEX", "FEY", "FEZ", "TEX", "ONMOUSE", "ONMOUSE2",
                        "ONMOUSE3", "COLOR", "TRIM", "LINT", "LINT2",
                    ],
                ),
            ],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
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
        "EXIST", "E", "A", "T", "TA", "X", "Y", "Z", "MODE", "SX", "SY", "ONMOUSE", "ONMOUSE2", "ONMOUSE3", "COLOR",
        "TRIM", "LINT", "LINT2",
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
                TextureRef::Asset(key) if &key[..] == b"top" => Some(SizeU32 { width: 10, height: 10 }),
                _ => Some(SizeU32 { width: 10, height: 10 }),
            }
        }
        fn sample(&mut self, texture: &TextureRef, _: i64, _: i64) -> Option<[u8; 4]> {
            match texture {
                TextureRef::Asset(key) if &key[..] == b"top" => Some([0, 0, 0, 0]),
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
    let below = LayerId::new(b":/W0/below");
    state.create_image(&below, TextureRef::SolidBlack1x1, None);
    {
        let layer = std::rc::Rc::make_mut(&mut state.nodes.get_mut(&below).unwrap().layer);
        layer.fill = Some([1, 2, 3, 255]);
        layer.z = 1;
        layer.kind = LayerKind::Image {
            size: Some(SizeU32 { width: 10, height: 10 }),
        };
    }
    let top = LayerId::new(b":/W0/top");
    state.set_asset_size(b"top", SizeU32 { width: 10, height: 10 });
    state.create_image(
        &top,
        TextureRef::Asset(std::sync::Arc::from(&b"top"[..])),
        Some(SizeU32 { width: 10, height: 10 }),
    );
    {
        let layer = std::rc::Rc::make_mut(&mut state.nodes.get_mut(&top).unwrap().layer);
        layer.visible = false;
        layer.z = 2;
    }
    state.set_pointer(0, 0);
    let args = vec![
        ArgValue::new(slot("ID"), Value::Str(b":/W0/top".to_vec())),
        ArgValue::new(slot("ONMOUSE"), Value::Int(1)),
    ];
    let value = state.query_info_with("CGINFO", &args, Some(&mut TopSampler)).unwrap();
    assert_eq!(value, Value::Int(0));
}

#[test]
fn cginfo_color_of_a_missing_asset_answers_the_default_gray() {
    struct SizeOnlySampler;
    impl TextureSampler for SizeOnlySampler {
        fn size(&mut self, _: &TextureRef) -> Option<SizeU32> {
            Some(SizeU32 { width: 1, height: 1 })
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
    let id = LayerId::new(b":/W0/miss");
    state.resident_assets.mark_missing(b"missing.png");
    state.create_image(&id, TextureRef::Asset(std::sync::Arc::from(&b"missing.png"[..])), None);
    assert_eq!(color(&state, Some(&mut SizeOnlySampler)), Value::Int(0x808080));
    let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
    let id = LayerId::new(b":/W0/miss");
    state.create_image(&id, TextureRef::Asset(std::sync::Arc::from(&b"unfrozen.png"[..])), None);
    assert_eq!(color(&state, Some(&mut SizeOnlySampler)), Value::Int(0x808080));
}

#[test]
fn failed_asset_loader_marks_asset_missing_and_keeps_copy_paint_command_time() {
    let table = cginfo_table();
    let mut state = GfxState::new(table, GfxConfig::new(Viewport::new(32, 32)));
    let src = LayerId::new(b":/W0/src");
    let dst = LayerId::new(b":/W0/dst");
    state.create_image(&src, TextureRef::Asset(std::sync::Arc::from(&b"absent.png"[..])), None);
    state.create_image(&dst, TextureRef::SolidBlack1x1, Some(SizeU32 { width: 8, height: 8 }));
    state.set_asset_loader(|_| None);
    state.set_glyph_loader(|_| None);

    let paint = |st: &mut GfxState, id: &LayerId, set: i64| {
        st.cgact_image(yu_gfx::op::ImageOpInput {
            name: "RECTPAINT3",
            action: yu_gfx::ImageAction::RectPaint3,
            source: id.clone(),
            target: None,
            set: Some(yu_gfx::EngineValue::Int(set)),
            set2: None,
            set_str: None,
            sx: None,
            sy: None,
            x: None,
            y: None,
            x2: None,
            y2: None,
            region_from_fixed: false,
        });
    };
    paint(&mut state, &dst, 0xff102030);

    state.cgact_copy(
        yu_gfx::CopyKind::Copy2,
        &src,
        &dst,
        yu_gfx::state::CopyOffsetPair {
            x: None,
            y: None,
            x2: None,
            y2: None,
        },
    );
    assert!(state.copies().is_empty(), "missing FILE asset copies at command time");
    assert!(state.images().is_empty());

    let copied = state.layer_surface(&dst).expect("destination frozen surface");
    assert_eq!(copied.canvas(), SizeU32 { width: 1, height: 1 });
    assert_eq!(copied.to_texture().rgba, [128, 128, 128, 0]);

    paint(&mut state, &dst, 0xff405060);
    assert!(
        state.images().is_empty(),
        "repaint after command-time copy must not enter image_log"
    );
    assert_eq!(state.layer_surface(&dst).unwrap().to_texture().rgba, [64, 80, 96, 255]);

    let last = state.layer_surface(&dst).unwrap();
    assert_eq!(last.pixel(0, 0), Some([64, 80, 96, 255]));
    assert_eq!(last.to_texture().rgba, [64, 80, 96, 255]);
}
