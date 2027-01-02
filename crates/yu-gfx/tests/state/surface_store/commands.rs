use yu_gfx::FrozenSurface;
use yu_gfx::SizeU32;
use yu_gfx::SurfaceAuthority;
use yu_gfx::SurfaceCommandKind;
use yu_gfx::TextureRef;
use yu_gfx::op::CopyRegion;
use yu_gfx::surface::Paint;
use yu_gfx::surface::cgact_filter::CgactFilterOp;
use yu_gfx::surface::command::SurfaceOp;
use yu_gfx::surface::merge::Blend;
use yu_gfx::text::TextDraw;
use yu_model::value::Value;

use crate::surface_store::HALF_RED;
use crate::surface_store::PAINT_SET;
use crate::surface_store::Scene;
use crate::surface_store::layer_id;

#[test]
fn commands_record_every_op_class() {
    let mut scene = Scene::new();
    scene.cg("T", "t.png", 10);
    scene.publish_sized(b"t.png", &[0; 4].repeat(16), 4, 4);
    scene.paint("T", PAINT_SET);
    scene.merge("T", "T");
    scene.call(
        "CGACT",
        vec![
            scene.arg("CGACT", "ID", Value::Str(b"T".to_vec())),
            scene.arg("CGACT", "RECTPAINT3", Value::Int(1)),
            scene.arg("CGACT", "SET", Value::Int(PAINT_SET)),
            scene.arg("CGACT", "X", Value::Int(1)),
            scene.arg("CGACT", "Y", Value::Int(1)),
            scene.arg("CGACT", "X2", Value::Int(2)),
            scene.arg("CGACT", "Y2", Value::Int(2)),
        ],
    );
    scene.call(
        "CGACT",
        vec![
            scene.arg("CGACT", "ID", Value::Str(b"T".to_vec())),
            scene.arg("CGACT", "SIZE2", Value::Int(1)),
            scene.arg("CGACT", "SX", Value::Int(8)),
            scene.arg("CGACT", "SY", Value::Int(8)),
        ],
    );
    scene.copy2("T", "C");
    scene.cg("R", "r.png", 30);
    scene.publish_sized(b"r.png", &[0; 4].repeat(16), 4, 4);
    scene.call(
        "CGACT",
        vec![
            scene.arg("CGACT", "ID", Value::Str(b"R".to_vec())),
            scene.arg("CGACT", "RECTPAINT3", Value::Int(1)),
            scene.arg("CGACT", "SET", Value::Int(PAINT_SET)),
            scene.arg("CGACT", "X", Value::Int(1)),
            scene.arg("CGACT", "Y", Value::Int(1)),
            scene.arg("CGACT", "X2", Value::Int(2)),
            scene.arg("CGACT", "Y2", Value::Int(2)),
        ],
    );
    scene.call(
        "CGACT",
        vec![
            scene.arg("CGACT", "ID", Value::Str(b"R".to_vec())),
            scene.arg("CGACT", "SIZE2", Value::Int(1)),
            scene.arg("CGACT", "SX", Value::Int(8)),
            scene.arg("CGACT", "SY", Value::Int(8)),
        ],
    );
    scene.call(
        "CGACT",
        vec![
            scene.arg("CGACT", "ID", Value::Str(b"R".to_vec())),
            scene.arg("CGACT", "TRIM", Value::Int(1)),
            scene.arg("CGACT", "SET", Value::Int(15)),
        ],
    );
    let name = |name: &str| String::from_utf8_lossy(layer_id(name).as_bytes()).into_owned();
    let ops = scene.ops();
    let painted = [0u8, 0, 255, 255];
    assert_eq!(
        ops,
        vec![
            (
                name("T"),
                SurfaceOp::Repaint {
                    paint: Paint::Color(painted),
                    region: None
                }
            ),
            (
                name("T"),
                SurfaceOp::Merge(Blend {
                    second: false,
                    offset: (0, 0),
                    src_alpha: 256,
                    dst_alpha: 256,
                })
            ),
            (
                name("T"),
                SurfaceOp::Filter {
                    region: Some((1, 1, 2, 2)),
                    op: CgactFilterOp::RectPaint3(PAINT_SET),
                }
            ),
            (
                name("T"),
                SurfaceOp::Scale {
                    size: SizeU32 { width: 8, height: 8 },
                    linear: true,
                    region: None,
                }
            ),
            (
                name("C"),
                SurfaceOp::Copy {
                    region: CopyRegion::Full,
                    display: SizeU32 { width: 8, height: 8 },
                }
            ),
            (
                name("R"),
                SurfaceOp::Filter {
                    region: Some((1, 1, 2, 2)),
                    op: CgactFilterOp::RectPaint3(PAINT_SET),
                }
            ),
            (
                name("R"),
                SurfaceOp::Scale {
                    size: SizeU32 { width: 8, height: 8 },
                    linear: true,
                    region: None,
                }
            ),
            (
                name("R"),
                SurfaceOp::Filter {
                    region: None,
                    op: CgactFilterOp::Trim(15),
                }
            ),
        ]
    );
    let trimmed = scene
        .state
        .surfaces
        .surface_version(&layer_id("R"))
        .expect("trimmed version");
    assert_eq!(trimmed.canvas(), SizeU32 { width: 6, height: 6 });
    assert_eq!(
        scene.state.layer_surface_size(&layer_id("R")),
        Some(SizeU32 { width: 6, height: 6 }),
        "TRIM installs the trimmed size before the command returns"
    );
}

#[test]
fn trim_materializes_a_legacy_layer_before_it_crops() {
    let mut scene = Scene::new();
    scene.cg("A", "a.png", 10);
    scene.cg("R", "r.png", 30);
    scene.merge("A", "R");
    scene.publish(b"a.png", &HALF_RED);
    scene.publish_sized(b"r.png", &[0; 4].repeat(16), 4, 4);
    assert_eq!(
        scene.state.surfaces.surface_authority(&layer_id("R")),
        SurfaceAuthority::Legacy
    );
    scene.call(
        "CGACT",
        vec![
            scene.arg("CGACT", "ID", Value::Str(b"R".to_vec())),
            scene.arg("CGACT", "RECTPAINT3", Value::Int(1)),
            scene.arg("CGACT", "SET", Value::Int(PAINT_SET)),
            scene.arg("CGACT", "X", Value::Int(1)),
            scene.arg("CGACT", "Y", Value::Int(1)),
            scene.arg("CGACT", "X2", Value::Int(2)),
            scene.arg("CGACT", "Y2", Value::Int(2)),
        ],
    );
    scene.call(
        "CGACT",
        vec![
            scene.arg("CGACT", "ID", Value::Str(b"R".to_vec())),
            scene.arg("CGACT", "TRIM", Value::Int(1)),
            scene.arg("CGACT", "SET", Value::Int(15)),
        ],
    );
    assert_eq!(
        scene.state.surfaces.surface_authority(&layer_id("R")),
        SurfaceAuthority::Resident
    );
    let trimmed = scene
        .state
        .surfaces
        .surface_version(&layer_id("R"))
        .expect("trimmed version");
    assert_eq!(trimmed.kind, SurfaceCommandKind::Filter);
    assert_eq!(
        scene.ops(),
        vec![
            (
                name_of("R"),
                SurfaceOp::Merge(Blend {
                    second: false,
                    offset: (0, 0),
                    src_alpha: 256,
                    dst_alpha: 256
                }),
            ),
            (
                name_of("R"),
                SurfaceOp::Filter {
                    region: Some((1, 1, 2, 2)),
                    op: CgactFilterOp::RectPaint3(4278190335),
                }
            ),
            (
                name_of("R"),
                SurfaceOp::Filter {
                    region: None,
                    op: CgactFilterOp::Trim(15),
                }
            ),
        ],
        "the deferred merge runs before the paint and the trim"
    );
    assert_eq!(trimmed.canvas(), SizeU32 { width: 3, height: 3 });
    assert_eq!(
        scene.state.layer_surface_size(&layer_id("R")),
        Some(SizeU32 { width: 3, height: 3 }),
        "the crop covers the merged pixel at the origin and the painted region"
    );
}

fn name_of(name: &str) -> String {
    String::from_utf8_lossy(layer_id(name).as_bytes()).into_owned()
}

#[test]
fn text_paint_is_a_surface_command_carrying_the_vertical_style() {
    let mut scene = Scene::new();
    scene.cg("T", "t.png", 10);
    scene.publish_sized(b"t.png", &[0; 4].repeat(64), 8, 8);
    scene.state.text.set_vertical_text(true);
    scene.state.text.set_text_rasterizer(|_| Some(Box::new(|_, _, _| {})));
    scene.call(
        "CGACT",
        vec![
            scene.arg("CGACT", "ID", Value::Str(b"T".to_vec())),
            scene.arg("CGACT", "TEXT", Value::Int(1)),
            scene.arg("CGACT", "SETSTR", Value::Str(vec![0x81, 0x75])),
            scene.arg("CGACT", "X", Value::Int(3)),
            scene.arg("CGACT", "Y", Value::Int(4)),
        ],
    );
    let base = yu_gfx::text::TextStyle::default();
    let expected = TextDraw {
        target: layer_id("T"),
        bytes: vec![0x81, 0x75],
        x: 3 + base.size_x * -5 / 100,
        y: 4 + base.size_y * 5 / 100,
        style: yu_gfx::text::TextStyle { vertical: true, ..base },
        set: 0,
        bno: None,
        image: None,
    };
    assert_eq!(scene.ops(), vec![(name_of("T"), SurfaceOp::Text(expected))]);
    assert_eq!(
        scene.state.surfaces.surface_version(&layer_id("T")).map(|v| v.kind),
        Some(SurfaceCommandKind::Paint),
        "the glyph painted into the layer version at command time"
    );
    assert!(
        scene.state.text.text_draws.is_empty(),
        "nothing is left for a frame-time text stage"
    );
}

#[test]
fn load_installs_the_image_as_a_version_in_a_new_epoch() {
    let mut scene = Scene::new();
    scene.cg("T", "t.png", 10);
    scene.publish_sized(b"t.png", &[0; 4].repeat(64), 8, 8);
    scene.paint("T", PAINT_SET);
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
    let before = scene
        .state
        .surfaces
        .surface_version(&layer_id("T"))
        .expect("painted version");
    assert_eq!(before.key.epoch, 0);

    assert!(
        !scene
            .state
            .install_captured(&layer_id("T"), SizeU32 { width: 3, height: 2 }, vec![0; 23]),
        "size mismatch rejected"
    );
    assert!(
        !scene.state.install_captured(
            &layer_id(":/W0/absent/child"),
            SizeU32 { width: 1, height: 1 },
            vec![0; 4]
        ),
        "orphan rejected"
    );
    let rgba: Vec<u8> = (0..6)
        .flat_map(|i| [i as u8 * 10, 255 - i as u8 * 10, i as u8 * 5, 255])
        .collect();
    assert!(
        scene
            .state
            .install_captured(&layer_id("T"), SizeU32 { width: 3, height: 2 }, rgba.clone())
    );
    let loaded = scene
        .state
        .surfaces
        .surface_version(&layer_id("T"))
        .expect("loaded version");
    assert_eq!(loaded.kind, SurfaceCommandKind::Load);
    assert_eq!(loaded.key.epoch, 1, "LOAD starts a new layer epoch");
    assert_eq!(loaded.canvas(), SizeU32 { width: 3, height: 2 });
    assert_eq!(loaded.pixels(yu_gfx::HoldKind::LiveSurface).get().rgba, rgba);
    assert_eq!(
        scene.state.tree.layer(&layer_id("T")).map(|l| l.texture.clone()),
        Some(TextureRef::Snapshot(loaded.snapshot.expect("bound to the layer")))
    );
    assert!(scene.state.frame().text_draws.is_empty(), "LOAD clears the old text");
    assert_eq!(scene.ops().last().map(|(_, op)| op.clone()), Some(SurfaceOp::Load));
    assert_eq!(
        scene
            .state
            .layer_surface(&layer_id("T"))
            .map(|s: FrozenSurface| s.to_texture().rgba),
        Some(rgba)
    );

    assert!(scene.state.install_captured(
        &layer_id(":/W0/fresh"),
        SizeU32 { width: 1, height: 1 },
        vec![1, 2, 3, 4]
    ));
    assert_eq!(
        scene
            .state
            .surfaces
            .surface_version(&layer_id(":/W0/fresh"))
            .map(|v| v.key.epoch),
        Some(1),
        "LOAD always establishes a new epoch, also for a layer it just created"
    );
}
