use yu_gfx::frame::Viewport;
use yu_gfx::layer::CopyId;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::SizeU32;
use yu_gfx::layer::TextureRef;
use yu_gfx::op::CopyKind;
use yu_gfx::op::ImageAction;
use yu_gfx::state::CopyOffsetPair;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::table::ParamTable;
use yu_model::tables::YscmTable;

pub(super) fn state() -> GfxState {
    let table = yu_format::script::yscm::CommandTable {
        version: 474,
        commands: Vec::new(),
        messages: Vec::new(),
        key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
    };
    let params = ParamTable::new(YscmTable::from_format(table).unwrap());
    GfxState::new(params, GfxConfig::new(Viewport::new(1024, 768)))
}

#[test]
fn repeated_cross_scale_reuse_follows_the_input_texture_not_a_buffer_address() {
    let mut state = state();
    let assets = yu_gfx::ResidentAssets::default();
    let mut store = Vec::new();
    let publish = |store: &mut Vec<std::rc::Rc<yu_gfx::surface::Texture>>, name: &[u8], base: u8| {
        let key: std::rc::Rc<[u8]> = std::rc::Rc::from(name);
        let pixels = std::rc::Rc::new(yu_gfx::surface::Texture {
            width: 4,
            height: 2,
            rgba: (0..8u8)
                .flat_map(|n| [base.wrapping_add(n * 3), n, 255 - n, 255])
                .collect(),
        });
        assets.publish(key.clone(), &pixels);
        store.push(pixels);
        key.to_vec()
    };
    let a = LayerId::new(b":/W0/A");
    let b = LayerId::new(b":/W0/B");
    let c = LayerId::new(b":/W0/C");
    let d = LayerId::new(b":/W0/D");
    for (layer, name, base) in [(&a, b"a.png".as_slice(), 0), (&d, b"d.png".as_slice(), 40)] {
        state.create_image(
            layer,
            TextureRef::Asset(std::sync::Arc::from(publish(&mut store, name, base))),
            Some(SizeU32 { width: 4, height: 2 }),
        );
    }
    state.assets.set_resident_assets(assets);
    state.cgact_copy(
        CopyKind::Copy2,
        &a,
        &c,
        CopyOffsetPair {
            x: None,
            y: None,
            x2: None,
            y2: None,
        },
    );
    let clean = |state: &GfxState| {
        assert!(
            state
                .diag
                .diagnostics()
                .iter()
                .all(|diag| matches!(diag.severity, "Info" | "Verbose")),
            "{:?}",
            state.diag.diagnostics()
        );
    };
    let size2 = |state: &mut GfxState, input: &LayerId| {
        state.cgact_image(yu_gfx::op::ImageOpInput {
            name: "SIZE2",
            action: ImageAction::SizeBilinear,
            source: input.clone(),
            target: Some(b.clone()),
            set: None,
            set2: None,
            set_str: None,
            sx: Some(2.0),
            sy: Some(1.0),
            x: None,
            y: None,
            x2: None,
            y2: None,
            region_from_fixed: false,
        });
        clean(state);
    };
    let version = |state: &GfxState| match &state.tree.nodes[&b].layer.texture {
        TextureRef::Snapshot(id) => *id,
        other => panic!("B shows {other:?}"),
    };
    let pixels =
        |state: &GfxState, id: CopyId| state.surfaces.frozen_surface(id).unwrap().pixel(0, 0).unwrap().to_vec();
    size2(&mut state, &c);
    let first = version(&state);
    size2(&mut state, &c);
    assert_eq!(version(&state), first);
    let first_pixels = pixels(&state, first);
    state.cgact_copy(
        CopyKind::Copy2,
        &d,
        &c,
        CopyOffsetPair {
            x: None,
            y: None,
            x2: None,
            y2: None,
        },
    );
    clean(&state);
    assert!(matches!(state.tree.nodes[&c].layer.texture, TextureRef::Snapshot(_)));
    size2(&mut state, &c);
    let second = version(&state);
    assert_ne!(second, first);
    assert_ne!(pixels(&state, second), first_pixels);
    size2(&mut state, &c);
    assert_eq!(version(&state), second);
}

#[test]
fn identical_scales_of_one_input_share_pixels_across_targets() {
    let mut state = state();
    let assets = yu_gfx::ResidentAssets::default();
    let key: std::rc::Rc<[u8]> = std::rc::Rc::from(b"a.png".as_slice());
    let pixels = std::rc::Rc::new(yu_gfx::surface::Texture {
        width: 4,
        height: 2,
        rgba: (0..8u8).flat_map(|n| [n * 3, n, 255 - n, 255]).collect(),
    });
    assets.publish(key.clone(), &pixels);
    let a = LayerId::new(b":/W0/A");
    let b = LayerId::new(b":/W0/B");
    let c = LayerId::new(b":/W0/C");
    let d = LayerId::new(b":/W0/D");
    state.create_image(
        &a,
        TextureRef::Asset(std::sync::Arc::from(&key[..])),
        Some(SizeU32 { width: 4, height: 2 }),
    );
    state.assets.set_resident_assets(assets);
    let _ = pixels;
    let size2 = |state: &mut GfxState, target: &LayerId, width: f64, height: f64| {
        state.cgact_image(yu_gfx::op::ImageOpInput {
            name: "SIZE2",
            action: ImageAction::SizeBilinear,
            source: a.clone(),
            target: Some(target.clone()),
            set: None,
            set2: None,
            set_str: None,
            sx: Some(width),
            sy: Some(height),
            x: None,
            y: None,
            x2: None,
            y2: None,
            region_from_fixed: false,
        });
        assert!(
            state
                .diag
                .diagnostics()
                .iter()
                .all(|diag| matches!(diag.severity, "Info" | "Verbose")),
            "{:?}",
            state.diag.diagnostics()
        );
    };
    let version = |state: &GfxState, layer: &LayerId| match &state.tree.nodes[layer].layer.texture {
        TextureRef::Snapshot(id) => *id,
        other => panic!("{:?} shows {other:?}", layer.display()),
    };
    size2(&mut state, &b, 2.0, 1.0);
    size2(&mut state, &c, 2.0, 1.0);
    size2(&mut state, &d, 1.0, 1.0);
    let (sb, sc, sd) = (version(&state, &b), version(&state, &c), version(&state, &d));
    assert_ne!(sb, sc);
    let rgba = |state: &GfxState, id: CopyId| state.surfaces.frozen_surface(id).unwrap().to_texture().rgba;
    let fresh = state
        .layer_surface(&a)
        .unwrap()
        .scaled(SizeU32 { width: 2, height: 1 }, true, None, state.config.scale_profile)
        .to_texture()
        .rgba;
    assert_eq!(rgba(&state, sb), fresh);
    assert_eq!(rgba(&state, sc), fresh);
    assert_ne!(rgba(&state, sd), fresh);
}
