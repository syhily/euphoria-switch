use std::rc::Rc;

use yu_gfx::Pixels;
use yu_gfx::frame::Viewport;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::LayerKind;
use yu_gfx::layer::SizeU32;
use yu_gfx::layer::TextureRef;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::table::ParamTable;
use yu_model::tables::YscmTable;
use yu_model::value::Value;
use yu_test_support::evidence;

use crate::support::add;

#[test]
fn copy2_freezes_the_copy_independently_of_the_source() {
    use yu_model::event::ArgValue;
    use yu_model::event::Domain;
    use yu_model::event::VmEvent;
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::nested_u8;

    let evidence = evidence!("merge_copy_vectors.flat.tsv");
    let params = ["ID", "ID2", "COPY", "COPY2"];
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: vec![yu_format::script::yscm::Command {
                name: "CGACT".into(),
                argc: params.len() as u8,
                args: params
                    .iter()
                    .map(|n| yu_format::script::yscm::Arg {
                        name: (*n).into(),
                        flag: u8::from(matches!(*n, "ID" | "ID2")),
                        kind: 0,
                    })
                    .collect(),
            }],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let v = nested_u8(get(&evidence, "copy2_freeze.copied_pixel"));
    let copied = [v[0], v[1], v[2], v[3]];
    let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
    let a = add(&mut state, "A", 256, 0);
    let b = add(&mut state, "B", 256, 1);
    for (id, fill) in [(&a, copied), (&b, [1, 2, 3, 4])] {
        let l = Rc::make_mut(&mut state.tree.nodes.get_mut(id).expect("layer").layer);
        l.fill = Some(fill);
        l.kind = LayerKind::Image {
            size: Some(SizeU32 { width: 4, height: 4 }),
        };
    }
    let slot = |n: &str| table.params("CGACT").unwrap().iter().position(|p| p.name == n).unwrap() as u8;
    state.on_event(
        &(VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CGACT".into(),
            args: vec![
                ArgValue::new(slot("ID"), Value::Str(b"A".to_vec())),
                ArgValue::new(slot("ID2"), Value::Str(b"B".to_vec())),
                ArgValue::new(slot("COPY2"), Value::Int(1)),
            ],
            script: None,
            pc: None,
        }),
    );
    let TextureRef::Snapshot(id) = state.tree.nodes[&b].layer.texture else {
        panic!(
            "COPY2 must leave ID2 on a frozen snapshot: {:?}",
            state.tree.nodes[&b].layer.texture
        );
    };
    let frozen = state
        .surfaces
        .frozen_surface(id)
        .expect("frozen copy")
        .to_texture()
        .rgba;
    assert_eq!(frozen.chunks_exact(4).count(), 16);
    assert!(frozen.chunks_exact(4).all(|p| p == copied));
    let rebind = |state: &mut GfxState, texture: TextureRef, fill: Option<[u8; 4]>| {
        let l = Rc::make_mut(&mut state.tree.nodes.get_mut(&a).expect("A").layer);
        l.texture = texture;
        l.fill = fill;
    };
    assert_eq!(get(&evidence, "copy2_freeze.source_overwrite_ignored"), "true");
    rebind(&mut state, TextureRef::SolidBlack1x1, Some([0x99; 4]));
    assert_eq!(
        state
            .surfaces
            .frozen_surface(id)
            .expect("frozen copy")
            .to_texture()
            .rgba,
        frozen
    );
    assert_eq!(get(&evidence, "copy2_freeze.source_destroy_ignored"), "true");
    rebind(&mut state, TextureRef::None, None);
    assert_eq!(
        state
            .surfaces
            .frozen_surface(id)
            .expect("frozen copy")
            .to_texture()
            .rgba,
        frozen
    );
    assert_eq!(get(&evidence, "copy2_freeze.same_name_rebind_ignored"), "true");
    rebind(&mut state, TextureRef::SolidBlack1x1, Some([0x77; 4]));
    assert_eq!(
        state
            .surfaces
            .frozen_surface(id)
            .expect("frozen copy")
            .to_texture()
            .rgba,
        frozen
    );
    assert_eq!(get(&evidence, "copy2_freeze.site_count"), "90");
}

#[test]
fn copy2_region_boundaries_match_0474_vectors() {
    use yu_model::event::ArgValue;
    use yu_model::event::Domain;
    use yu_model::event::VmEvent;
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::nested_u8;

    let evidence = evidence!("render_boundary_vectors.flat.tsv");
    let params = ["ID", "ID2", "X", "Y", "X2", "Y2", "COPY2"];
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: vec![yu_format::script::yscm::Command {
                name: "CGACT".into(),
                argc: params.len() as u8,
                args: params
                    .iter()
                    .map(|n| yu_format::script::yscm::Arg {
                        name: (*n).into(),
                        flag: u8::from(matches!(*n, "ID" | "ID2")),
                        kind: 0,
                    })
                    .collect(),
            }],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let v = nested_u8(get(&evidence, "copy2_same_layer_region.state.pixels"));
    let corner = [v[0], v[1], v[2], v[3]];
    assert_eq!(v.len(), 16, "a 2x2 window");
    let size_of = |key: &str| -> (u32, u32) {
        (
            get(&evidence, &format!("{key}.state.w")).parse().unwrap(),
            get(&evidence, &format!("{key}.state.h")).parse().unwrap(),
        )
    };
    let copy = |args: &[(i64, i64, i64, i64)], same_layer: bool| -> GfxState {
        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let a = add(&mut state, "A", 256, 0);
        let b = add(&mut state, "B", 256, 1);
        for (id, fill) in [(&a, corner), (&b, [9; 4])] {
            let l = Rc::make_mut(&mut state.tree.nodes.get_mut(id).expect("layer").layer);
            l.fill = Some(fill);
            l.kind = LayerKind::Image {
                size: Some(SizeU32 { width: 4, height: 4 }),
            };
        }
        let slot = |n: &str| table.params("CGACT").unwrap().iter().position(|p| p.name == n).unwrap() as u8;
        let mut ev = vec![
            ArgValue::new(slot("ID"), Value::Str(b"A".to_vec())),
            ArgValue::new(slot("ID2"), Value::Str(if same_layer { b"A" } else { b"B" }.to_vec())),
        ];
        for (x, y, x2, y2) in args {
            ev.push(ArgValue::new(slot("X"), Value::Int(*x)));
            ev.push(ArgValue::new(slot("Y"), Value::Int(*y)));
            ev.push(ArgValue::new(slot("X2"), Value::Int(*x2)));
            ev.push(ArgValue::new(slot("Y2"), Value::Int(*y2)));
        }
        ev.push(ArgValue::new(slot("COPY2"), Value::Int(1)));
        state.on_event(
            &(VmEvent::DomainCall {
                frame: 1,
                domain: Domain::Graphics,
                name: "CGACT".into(),
                args: ev,
                script: None,
                pc: None,
            }),
        );
        state
    };
    for (key, region, same_layer) in [
        ("copy2_same_layer_region", [(2, 2, 3, 3)], true),
        ("copy2_overhang_clips_to_source", [(2, 2, 9, 9)], false),
    ] {
        let state = copy(&region, same_layer);
        let target = if same_layer {
            LayerId::new(b":/W0/A")
        } else {
            LayerId::new(b":/W0/B")
        };
        let TextureRef::Snapshot(id) = state.tree.nodes[&target].layer.texture else {
            panic!("{key}: COPY2 leaves a frozen snapshot");
        };
        let tex = state.surfaces.frozen_surface(id).expect("frozen copy").to_texture();
        assert_eq!((tex.width, tex.height), size_of(key), "{key}");
        assert!(
            tex.rgba.chunks_exact(4).all(|p| p == corner),
            "{key}: the (2,2) corner pixel everywhere"
        );
    }
    let one = nested_u8(get(&evidence, "copy2_1x1.state.pixels"));
    let source_one = [one[0], one[1], one[2], one[3]];
    let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
    let a = add(&mut state, "A", 256, 0);
    let b = add(&mut state, "B", 256, 1);
    for (id, fill) in [(&a, source_one), (&b, [1, 2, 3, 4])] {
        let l = Rc::make_mut(&mut state.tree.nodes.get_mut(id).expect("layer").layer);
        l.fill = Some(fill);
        l.kind = LayerKind::Image {
            size: Some(SizeU32 { width: 1, height: 1 }),
        };
    }
    let slot = |n: &str| table.params("CGACT").unwrap().iter().position(|p| p.name == n).unwrap() as u8;
    state.on_event(
        &(VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CGACT".into(),
            args: vec![
                ArgValue::new(slot("ID"), Value::Str(b"A".to_vec())),
                ArgValue::new(slot("ID2"), Value::Str(b"B".to_vec())),
                ArgValue::new(slot("COPY2"), Value::Int(1)),
            ],
            script: None,
            pc: None,
        }),
    );
    let TextureRef::Snapshot(id) = state.tree.nodes[&b].layer.texture else {
        panic!("copy2_1x1 onto B: COPY2 leaves a frozen snapshot");
    };
    let tex = state.surfaces.frozen_surface(id).expect("copy").to_texture();
    assert_eq!((tex.width, tex.height), size_of("copy2_1x1"));
    assert_eq!(tex.rgba, source_one);

    assert_eq!(get(&evidence, "copy2_reversed_degenerate.fault"), "null");
    assert_eq!(
        (
            get(&evidence, "copy2_reversed_degenerate.w").parse::<u32>().unwrap(),
            get(&evidence, "copy2_reversed_degenerate.h").parse::<u32>().unwrap(),
        ),
        (0xffff_fffe, 0xffff_fffe),
        "the engine keeps the wrapped size; the port clamps to the corner pixel"
    );
    let state = copy(&[(3, 3, 0, 0)], false);
    let TextureRef::Snapshot(id) = state.tree.nodes[&LayerId::new(b":/W0/B")].layer.texture else {
        panic!("reversed region: COPY2 leaves a frozen snapshot");
    };
    let tex = state.surfaces.frozen_surface(id).expect("frozen copy").to_texture();
    assert_eq!((tex.width, tex.height), (1, 1));
    assert!(state.diag.diagnostics().is_empty(), "{:?}", state.diag.diagnostics());
}

#[test]
fn copy2_screen_source_freezes_the_presented_overlays() {
    use yu_gfx::layer::MovieOverlay;
    use yu_gfx::layer::RectI;
    use yu_gfx::layer::SubtitleOverlay;
    use yu_gfx::surface::ResidentAssets;
    use yu_gfx::surface::Texture;
    use yu_model::event::ArgValue;
    use yu_model::event::Domain;
    use yu_model::event::VmEvent;

    let params = ["ID", "ID2", "COPY2"];
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: vec![yu_format::script::yscm::Command {
                name: "CGACT".into(),
                argc: params.len() as u8,
                args: params
                    .iter()
                    .map(|n| yu_format::script::yscm::Arg {
                        name: (*n).into(),
                        flag: u8::from(matches!(*n, "ID" | "ID2")),
                        kind: 0,
                    })
                    .collect(),
            }],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let slot = |n: &str| table.params("CGACT").unwrap().iter().position(|p| p.name == n).unwrap() as u8;
    let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(4, 4)));
    let assets = ResidentAssets::default();
    state.assets.set_resident_assets(assets.clone());
    let a = add(&mut state, "A", 256, 0);
    let tree = [10, 20, 30, 255];
    Rc::make_mut(&mut state.tree.nodes.get_mut(&a).expect("layer").layer).fill = Some(tree);
    let movie = [200, 0, 0, 255];
    let subtitle = [0, 0, 255, 128];
    let mut keepalive = Vec::new();
    let publish = |keepalive: &mut Vec<Pixels>, key: &[u8], rgba: [u8; 4]| {
        let texture = Pixels::new_as(
            Texture {
                width: 1,
                height: 1,
                rgba: rgba.to_vec(),
            },
            yu_gfx::HoldKind::LiveSurface,
        );
        assets.publish(Rc::from(key), &texture);
        keepalive.push(texture);
    };
    publish(&mut keepalive, b"movie.png", movie);
    publish(&mut keepalive, b"sub.png", subtitle);
    let copy_screen = |state: &mut GfxState| {
        state.on_event(&VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CGACT".into(),
            args: vec![
                ArgValue::new(slot("ID"), Value::Str(b":/W0/".to_vec())),
                ArgValue::new(slot("ID2"), Value::Str(b"S".to_vec())),
                ArgValue::new(slot("COPY2"), Value::Int(1)),
            ],
            script: None,
            pc: None,
        });
    };
    let frozen = |state: &GfxState| -> yu_gfx::surface::Texture {
        let TextureRef::Snapshot(id) = state.tree.nodes[&LayerId::new(b":/W0/S")].layer.texture else {
            panic!(
                "COPY2 from the screen leaves a frozen snapshot: {:?}",
                state.diag.diagnostics()
            )
        };
        state.surfaces.frozen_surface(id).expect("frozen screen").to_texture()
    };
    let pixel = |tex: &yu_gfx::surface::Texture, x: usize, y: usize| -> [u8; 4] {
        let at = (y * tex.width as usize + x) * 4;
        tex.rgba[at..at + 4].try_into().expect("rgba pixel")
    };
    let subtitle_rect = RectI {
        x: 0,
        y: 0,
        width: 2,
        height: 4,
    };

    state.set_subtitle_overlay(Some(SubtitleOverlay {
        asset: b"sub.png".to_vec(),
        rect: subtitle_rect,
    }));
    copy_screen(&mut state);
    let tex = frozen(&state);
    assert_eq!((tex.width, tex.height), (4, 4));
    assert_eq!(pixel(&tex, 3, 0), tree, "the tree shows outside the subtitle");
    let tinted = pixel(&tex, 0, 0);
    assert_ne!(tinted, tree, "the subtitle is frozen over the tree");
    assert!(tinted[2] > tree[2], "the blue subtitle tint: {tinted:?}");

    state.set_movie_overlay(Some(MovieOverlay {
        asset: b"movie.png".to_vec(),
        rect: RectI {
            x: 0,
            y: 0,
            width: 4,
            height: 4,
        },
    }));
    copy_screen(&mut state);
    let tex = frozen(&state);
    for y in 0..4 {
        assert_eq!(pixel(&tex, 3, y), movie, "the movie replaces the tree");
        assert_ne!(pixel(&tex, 0, y), movie, "the subtitle stays over the movie");
    }
    assert!(
        state
            .diag
            .diagnostics()
            .iter()
            .all(|diag| !diag.detail.contains("waits for the next tick")),
        "{:?}",
        state.diag.diagnostics()
    );
}

#[test]
fn copy2_screen_source_freezes_the_tree_as_it_stands_at_the_command() {
    use yu_gfx::surface::ResidentAssets;
    use yu_gfx::surface::Texture;
    use yu_model::event::ArgValue;
    use yu_model::event::Domain;
    use yu_model::event::VmEvent;

    let command = |name: &str, args: &[&str]| yu_format::script::yscm::Command {
        name: name.into(),
        argc: args.len() as u8,
        args: args
            .iter()
            .map(|n| yu_format::script::yscm::Arg {
                name: (*n).into(),
                flag: u8::from(matches!(*n, "ID" | "ID2" | "FILE")),
                kind: 0,
            })
            .collect(),
    };
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: vec![
                command("CG", &["ID", "FILE", "Z"]),
                command("CGACT", &["ID", "ID2", "COPY2"]),
            ],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let slot = |cmd: &str, n: &str| table.params(cmd).unwrap().iter().position(|p| p.name == n).unwrap() as u8;
    let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(4, 4)));
    let assets = ResidentAssets::default();
    state.assets.set_resident_assets(assets.clone());
    let a = add(&mut state, "A", 256, 0);
    let shown_last_frame = [10, 20, 30, 255];
    Rc::make_mut(&mut state.tree.nodes.get_mut(&a).expect("layer").layer).fill = Some(shown_last_frame);
    let after = [200, 0, 0, 255];
    let later = [0, 200, 0, 255];
    let mut keepalive = Vec::new();
    for (key, rgba) in [(b"after.png".as_slice(), after), (b"later.png".as_slice(), later)] {
        let texture = Pixels::new_as(
            Texture {
                width: 1,
                height: 1,
                rgba: rgba.to_vec(),
            },
            yu_gfx::HoldKind::LiveSurface,
        );
        assets.publish(Rc::from(key), &texture);
        keepalive.push(texture);
    }
    let call = |state: &mut GfxState, frame: u64, cmd: &'static str, args: Vec<ArgValue>| {
        state.on_event(&VmEvent::DomainCall {
            frame,
            domain: Domain::Graphics,
            name: cmd.into(),
            args,
            script: None,
            pc: None,
        });
    };
    let cg = |state: &mut GfxState, file: &str| {
        call(
            state,
            2,
            "CG",
            vec![
                ArgValue::new(slot("CG", "ID"), Value::Str(b"A".to_vec())),
                ArgValue::new(slot("CG", "FILE"), Value::Str(file.as_bytes().to_vec())),
                ArgValue::new(slot("CG", "Z"), Value::Int(0)),
            ],
        );
    };
    let copy_screen = |state: &mut GfxState| {
        call(
            state,
            2,
            "CGACT",
            vec![
                ArgValue::new(slot("CGACT", "ID"), Value::Str(b":/W0/".to_vec())),
                ArgValue::new(slot("CGACT", "ID2"), Value::Str(b"S".to_vec())),
                ArgValue::new(slot("CGACT", "COPY2"), Value::Int(1)),
            ],
        );
    };
    let frozen = |state: &GfxState| -> yu_gfx::surface::Texture {
        let TextureRef::Snapshot(id) = state.tree.nodes[&LayerId::new(b":/W0/S")].layer.texture else {
            panic!(
                "COPY2 from the screen leaves a frozen snapshot: {:?}",
                state.diag.diagnostics()
            )
        };
        state.surfaces.frozen_surface(id).expect("frozen screen").to_texture()
    };
    let pixel = |tex: &yu_gfx::surface::Texture, x: usize, y: usize| -> [u8; 4] {
        let at = (y * tex.width as usize + x) * 4;
        tex.rgba[at..at + 4].try_into().expect("rgba pixel")
    };

    state.on_event(&VmEvent::FrameEnd { frame: 1 });
    cg(&mut state, "after.png");
    copy_screen(&mut state);
    let tex = frozen(&state);
    assert_eq!((tex.width, tex.height), (4, 4));
    assert_eq!(
        pixel(&tex, 0, 0),
        after,
        "the copy sees the tree as the CG left it, not the fill the previous frame showed"
    );
    assert_ne!(
        pixel(&tex, 1, 0),
        shown_last_frame,
        "the 1x1 asset no longer covers the row"
    );
    assert_ne!(pixel(&tex, 1, 0), after);

    cg(&mut state, "later.png");
    assert_eq!(
        pixel(&frozen(&state), 0, 0),
        after,
        "a later CG on the child does not reach the frozen screen"
    );
}
