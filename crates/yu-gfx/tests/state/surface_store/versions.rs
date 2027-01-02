use std::rc::Rc;

use yu_gfx::FrozenAsset;
use yu_gfx::Pixels;
use yu_gfx::SizeU32;
use yu_gfx::SurfaceCommandKind;
use yu_gfx::TextureRef;
use yu_gfx::surface::Texture;
use yu_gfx::text::TextDraw;
use yu_model::event::Domain;
use yu_model::event::VmEvent;
use yu_model::value::Value;

use crate::surface_store::HALF_RED;
use crate::surface_store::PAINT_SET;
use crate::surface_store::Scene;
use crate::surface_store::layer_id;

fn transition(scene: &mut Scene, args: Vec<(&str, Value)>) {
    let mut values = vec![scene.arg("CGACT", "ID", Value::Str(b"T".to_vec()))];
    values.extend(args.iter().map(|(name, value)| scene.arg("CGACT", name, value.clone())));
    scene.call("CGACT", values);
}

#[test]
fn transitions_produce_the_target_version_at_command_time() {
    let mut scene = Scene::new();
    for (name, file, rgba) in [
        ("T", &b"t.png"[..], [0u8, 0, 0, 0]),
        ("U", &b"u.png"[..], [10, 20, 30, 200]),
        ("V", &b"v.png"[..], [0, 0, 255, 128]),
        ("W", &b"w.png"[..], [60, 90, 120, 255]),
    ] {
        scene.cg(name, String::from_utf8_lossy(file).as_ref(), 10);
        scene.publish_sized(file, &rgba.repeat(16), 4, 4);
    }
    scene.paint("T", PAINT_SET);
    let w = layer_id("W");
    let surface = |name: &str| scene.state.layer_surface(&layer_id(name)).unwrap().to_texture();
    let (t, u, v) = (surface("T"), surface("U"), surface("V"));

    transition(
        &mut scene,
        vec![
            ("ID2", Value::Str(b"U".to_vec())),
            ("ID3", Value::Str(b"W".to_vec())),
            ("TRANSITION", Value::Int(1)),
            ("SET", Value::Int(128)),
        ],
    );
    let blended = yu_gfx::surface::transition::blend_transition_images(&t, &u, 128, Some((4, 4)));
    assert_eq!(scene.version_pixels("W").as_deref(), Some(blended.rgba.as_slice()));
    assert_eq!(
        scene.state.surfaces.surface_version(&w).map(|version| version.kind),
        Some(SurfaceCommandKind::Transition)
    );

    transition(
        &mut scene,
        vec![
            ("ID2", Value::Str(b"U".to_vec())),
            ("ID3", Value::Str(b"W".to_vec())),
            ("TRANSITION", Value::Int(1)),
            ("SET", Value::Int(200)),
            ("X", Value::Int(1)),
            ("Y", Value::Int(1)),
        ],
    );
    let anchored = yu_gfx::surface::transition::transition_into(blended, &t, &u, 1, 1, 200);
    assert_eq!(scene.version_pixels("W").as_deref(), Some(anchored.rgba.as_slice()));

    transition(
        &mut scene,
        vec![
            ("ID2", Value::Str(b"U".to_vec())),
            ("ID3", Value::Str(b"V".to_vec())),
            ("ID4", Value::Str(b"W".to_vec())),
            ("TRANSITION2", Value::Int(1)),
            ("SET", Value::Int(100)),
            ("SET2", Value::Int(50)),
        ],
    );
    let masked = yu_gfx::surface::transition::transition2_into(
        anchored,
        &t,
        &u,
        &v,
        yu_gfx::surface::transition::Transition2Params {
            dx: 0,
            dy: 0,
            set: 100,
            set2: 50,
        },
    );
    assert_eq!(scene.version_pixels("W").as_deref(), Some(masked.rgba.as_slice()));
    assert_eq!(
        scene
            .state
            .surfaces
            .surface_commands()
            .iter()
            .map(|command| command.op.kind())
            .collect::<Vec<_>>(),
        vec![
            SurfaceCommandKind::Paint,
            SurfaceCommandKind::Transition,
            SurfaceCommandKind::Transition,
            SurfaceCommandKind::Transition
        ]
    );

    scene.state.push_text_draw(
        &layer_id("T"),
        TextDraw {
            target: layer_id("T"),
            bytes: vec![b'A'],
            x: 0,
            y: 0,
            style: yu_gfx::text::TextStyle::default(),
            set: 0,
            bno: None,
            image: None,
        },
    );
    transition(
        &mut scene,
        vec![
            ("ID2", Value::Str(b"U".to_vec())),
            ("ID3", Value::Str(b"W".to_vec())),
            ("TRANSITION", Value::Int(1)),
            ("SET", Value::Int(64)),
        ],
    );
    assert!(
        scene
            .state
            .diag
            .diagnostics()
            .iter()
            .any(|diag| diag.detail.contains("could not be produced at command time")),
        "a source with pending text and no rasterizer reports at command time: {:?}",
        scene.state.diag.diagnostics()
    );
}

#[test]
fn movie_frames_resolve_at_command_time_and_reset_with_the_frame() {
    let mut scene = Scene::new();
    scene.cg("M", "t.png", 10);
    scene.publish_sized(b"t.png", &[0; 4].repeat(16), 4, 4);
    let loader_calls = Rc::new(std::cell::Cell::new(0));
    let counter = Rc::clone(&loader_calls);
    scene.state.assets.set_movie_loader(move |asset, frame| {
        assert_eq!(asset, b"film.ymv");
        counter.set(counter.get() + 1);
        Some(Pixels::new(Texture {
            width: 4,
            height: 4,
            rgba: if frame == 0 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }.repeat(16),
        }))
    });
    scene.state.set_movie_meta(
        b"film.ymv",
        yu_gfx::MovieInfo {
            frames: 2,
            width: 4,
            height: 4,
            fps: 1,
            has_alpha: false,
        },
    );
    let ymv = |scene: &mut Scene, frame: i64| {
        let args = vec![
            scene.arg("YMV", "ID", Value::Str(b"M".to_vec())),
            scene.arg("YMV", "FILE", Value::Str(b"film.ymv".to_vec())),
            scene.arg("YMV", "FRAME", Value::Int(frame)),
        ];
        scene.state.on_event(&VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Movie,
            name: "YMV".into(),
            args,
            script: None,
            pc: None,
        });
    };
    ymv(&mut scene, 0);
    let m = layer_id("M");
    assert!(matches!(
        scene.state.tree.layer(&m).map(|l| l.texture.clone()),
        Some(TextureRef::Movie { .. })
    ));
    assert_eq!(
        scene.state.layer_surface(&m).map(|s| s.pixel(0, 0)),
        Some(Some([255, 0, 0, 255]))
    );

    scene.copy2("M", "C");
    assert_eq!(
        scene
            .state
            .surfaces
            .surface_version(&layer_id("C"))
            .and_then(|v| v.pixel(3, 2)),
        Some([255, 0, 0, 255]),
        "the copy freezes the decoded frame"
    );
    scene.call(
        "CGACT",
        vec![
            scene.arg("CGACT", "ID", Value::Str(b"M".to_vec())),
            scene.arg("CGACT", "RECTPAINT3", Value::Int(1)),
            scene.arg("CGACT", "SET", Value::Int(PAINT_SET)),
            scene.arg("CGACT", "X", Value::Int(1)),
            scene.arg("CGACT", "Y", Value::Int(1)),
            scene.arg("CGACT", "X2", Value::Int(2)),
            scene.arg("CGACT", "Y2", Value::Int(2)),
        ],
    );
    let painted = scene
        .state
        .surfaces
        .surface_version(&m)
        .expect("movie frame materialized into a version");
    assert_eq!(painted.canvas(), SizeU32 { width: 4, height: 4 });
    assert_eq!(painted.pixel(0, 0), Some([255, 0, 0, 255]));
    assert_eq!(
        painted.pixel(1, 1),
        Some([0, 0, 255, 255]),
        "the paint lands on the decoded frame"
    );
    let before = loader_calls.get();
    ymv(&mut scene, 1);
    assert_eq!(
        scene.state.surfaces.surface_version(&m),
        None,
        "a frame change starts a new epoch"
    );
    assert_eq!(loader_calls.get(), before, "nothing decodes until a read");
    assert_eq!(
        scene.state.layer_surface(&m).map(|s| s.pixel(0, 0)),
        Some(Some([0, 0, 255, 255]))
    );
    assert_eq!(loader_calls.get(), before + 1);
}

#[test]
fn address_identity_never_reuses_while_weak_exists() {
    let key: Rc<[u8]> = Rc::from(&b"a.png"[..]);
    let size = SizeU32 { width: 8, height: 8 };
    let make = || FrozenAsset::from_pixels(Rc::clone(&key), Pixels::new(Texture::transparent(size))).unwrap();
    let first = make();
    let handle = first.weak_storage_handle();
    let old_identity = first.storage_identity();
    assert!(handle.is_alive());
    assert!(handle.matches(&first));
    drop(first);
    assert!(!handle.is_alive(), "the strong storage is gone");
    for _ in 0..256 {
        let later = make();
        assert_ne!(
            later.storage_identity(),
            old_identity,
            "a live weak handle pins the old allocation, so no cache key can observe the address again"
        );
        assert!(!handle.matches(&later));
    }
}

#[test]
fn freeze_frame_freezes_the_presentation_frame_by_reference() {
    let mut scene = Scene::new();
    scene.cg("A", "a.png", 10);
    scene.publish(b"a.png", &HALF_RED);
    scene.assets.set_alpha_channel(Rc::from(&b"a.png"[..]), true);
    let w0 = layer_id(":/W0");
    let (frame, target) = scene.state.freeze_frame(&w0).expect("the root freezes");
    assert_eq!(target, yu_gfx::pass::PassTarget::Screen);
    let screen = frame
        .passes
        .iter()
        .find(|pass| pass.target == yu_gfx::pass::PassTarget::Screen)
        .expect("the screen pass");
    let [yu_gfx::Op::Layer(layer)] = screen.ops.as_slice() else {
        panic!("one visible layer: {:?}", screen.ops);
    };
    let TextureRef::Snapshot(id) = &layer.texture else {
        panic!("the asset reference is rewritten to a snapshot: {:?}", layer.texture);
    };
    let surface = frame.frozen_pixels.get(id).expect("the snapshot has pixels");
    assert_eq!(surface.to_texture().rgba, HALF_RED);
    assert!(layer.alpha_aware, "the asset's alpha channel survives the rewrite");
    assert!(
        matches!(
            scene.state.tree.layer(&layer_id("A")).expect("live layer").texture,
            TextureRef::Asset(_)
        ),
        "the live layer keeps its asset"
    );

    Rc::make_mut(&mut scene.state.tree.nodes.get_mut(&layer_id("A")).expect("layer").layer)
        .transform
        .x = 1.5;
    assert!(
        scene.state.freeze_frame(&w0).is_ok(),
        "a fractional position is no refusal for the frame path"
    );

    let g = layer_id("G");
    scene.state.create_group(&g);
    Rc::make_mut(&mut scene.state.tree.nodes.get_mut(&g).expect("group").layer).kind = yu_gfx::LayerKind::Group {
        size: Some(SizeU32 { width: 0, height: 0 }),
    };
    scene.state.tree.invalidate_order(&g);
    match scene.state.freeze_frame(&g) {
        Err(yu_gfx::FreezeRefusal::GroupCanvasEmpty) => {}

        other => panic!("a zero-size group refuses: {other:?}"),
    }
}
