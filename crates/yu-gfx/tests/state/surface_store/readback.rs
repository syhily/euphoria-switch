use std::cell::Cell;
use std::cell::RefCell;
use std::rc::Rc;

use yu_gfx::Pixels;
use yu_gfx::SizeU32;
use yu_gfx::SurfaceCommandKind;
use yu_gfx::surface::Texture;
use yu_gfx::surface::version::gpu_surface;
use yu_gfx::text::TextDraw;
use yu_model::event::VmEvent;
use yu_model::value::Value;

use crate::surface_store::BLUE;
use crate::surface_store::MERGED;
use crate::surface_store::PAINT_SET;
use crate::surface_store::Scene;
use crate::surface_store::gpu_sink::FakeGpuSink;
use crate::surface_store::layer_id;

#[test]
fn lazy_readback_errors_are_not_memoized() {
    let failing = Rc::new(Cell::new(true));
    let switch = Rc::clone(&failing);
    let surface = gpu_surface(
        SizeU32 { width: 1, height: 1 },
        SizeU32 { width: 1, height: 1 },
        Rc::new(move || {
            if switch.get() {
                return Err(yu_diag::Diag::recoverable(
                    "gpu.fake.readback",
                    yu_diag::Boundary::Platform,
                ));
            }
            Ok(Pixels::new(Texture {
                width: 1,
                height: 1,
                rgba: vec![7, 8, 9, 255],
            }))
        }),
    );
    assert!(surface.read_pixels(yu_gfx::HoldKind::Readback).is_err());
    assert_eq!(
        surface.to_texture().rgba,
        [0, 0, 0, 0],
        "the infallible read falls back once"
    );
    assert!(
        surface.read_pixels(yu_gfx::HoldKind::Readback).is_err(),
        "nothing cached the fallback"
    );
    failing.set(false);
    assert_eq!(
        surface.read_pixels(yu_gfx::HoldKind::Readback).unwrap().get().rgba,
        [7, 8, 9, 255],
        "the next read retries"
    );
    assert_eq!(surface.to_texture().rgba, [7, 8, 9, 255]);
}

#[test]
fn failed_readback_keeps_the_old_version_and_reports() {
    fn settled_scene() -> Scene {
        let mut scene = Scene::new();
        scene.merged_scene();
        scene.state.on_event(&VmEvent::FrameStart { frame: 2 });
        assert_eq!(scene.version_pixels("B").as_deref(), Some(MERGED.as_slice()));
        scene
    }
    let merge = |scene: &mut Scene| {
        vec![
            scene.arg("CGACT", "ID", Value::Str(b"B".to_vec())),
            scene.arg("CGACT", "ID2", Value::Str(b"A".to_vec())),
            scene.arg("CGACT", "MERGE", Value::Int(1)),
        ]
    };
    let mut twin = settled_scene();
    let twin_readbacks = Rc::new(Cell::new(0));
    twin.state.surfaces.set_surface_sink(Box::new(FakeGpuSink {
        readbacks: Rc::clone(&twin_readbacks),
        failing: Rc::new(Cell::new(false)),
        executed: RefCell::new(Vec::new()),
        produced: RefCell::new(Vec::new()),
        pending: RefCell::new(None),
    }));
    twin.paint("B", PAINT_SET);
    let merge_op = merge(&mut twin);
    twin.call("CGACT", merge_op);
    let expected = twin.version_pixels("A").expect("the twin merges the gpu pixels");

    let mut scene = settled_scene();
    let readbacks = Rc::new(Cell::new(0));
    let failing = Rc::new(Cell::new(false));
    scene.state.surfaces.set_surface_sink(Box::new(FakeGpuSink {
        readbacks: Rc::clone(&readbacks),
        failing: Rc::clone(&failing),
        executed: RefCell::new(Vec::new()),
        produced: RefCell::new(Vec::new()),
        pending: RefCell::new(None),
    }));
    scene.paint("B", PAINT_SET);
    scene
        .state
        .surfaces
        .surface_version(&layer_id("B"))
        .expect("gpu version");
    assert_eq!(
        readbacks.get(),
        0,
        "nothing reads a gpu version back until a read point"
    );
    assert_eq!(scene.state.surfaces.surface_version(&layer_id("A")), None);

    failing.set(true);
    let merge_op = merge(&mut scene);
    scene.call("CGACT", merge_op.clone());
    assert_eq!(
        scene.state.surfaces.surface_version(&layer_id("A")),
        None,
        "a cpu kernel that could not read its gpu source publishes nothing"
    );
    assert_eq!(readbacks.get(), 1, "the kernel reached the sink once and failed");
    assert!(
        scene
            .state
            .diag
            .diagnostics()
            .iter()
            .any(|diag| diag.code.as_str() == "gpu.fake.readback"),
        "{:?}",
        scene.state.diag.diagnostics()
    );

    failing.set(false);
    scene.call("CGACT", merge_op);
    let merged = scene
        .state
        .surfaces
        .surface_version(&layer_id("A"))
        .expect("the retry publishes a version");
    assert_eq!(merged.kind, SurfaceCommandKind::Merge);
    assert_eq!(
        merged.pixels(yu_gfx::HoldKind::LiveSurface).get().rgba,
        expected,
        "the retry read the gpu pixels"
    );
    assert_eq!(
        readbacks.get(),
        2,
        "the failed read and the retry each reached the sink once"
    );
}

#[test]
fn catch_up_text_over_a_failed_readback_falls_back_without_caching() {
    let mut scene = Scene::new();
    scene.cg("B", "b.png", 10);
    scene.publish(b"b.png", &BLUE);
    let readbacks = Rc::new(Cell::new(0));
    let failing = Rc::new(Cell::new(false));
    scene.state.surfaces.set_surface_sink(Box::new(FakeGpuSink {
        readbacks: Rc::clone(&readbacks),
        failing: Rc::clone(&failing),
        executed: RefCell::new(Vec::new()),
        produced: RefCell::new(Vec::new()),
        pending: RefCell::new(None),
    }));
    scene.paint("B", PAINT_SET);
    scene.state.text.set_text_rasterizer(|_| {
        Some(Box::new(|rgba: &mut [u8], _: u32, _: u32| {
            rgba[..4].copy_from_slice(&[255, 0, 0, 255]);
        }))
    });
    let draw = TextDraw {
        target: layer_id("B"),
        bytes: vec![b'A'],
        x: 0,
        y: 0,
        style: yu_gfx::text::TextStyle::default(),
        set: 0,
        bno: None,
        image: None,
    };
    scene.state.push_text_draw(&layer_id("B"), draw);

    failing.set(true);
    assert!(scene.state.processed_layer_pixels(&layer_id("B")).is_none());
    scene.state.on_event(&VmEvent::FrameEnd { frame: 1 });
    assert!(
        scene
            .state
            .diag
            .diagnostics()
            .iter()
            .any(|diag| diag.code.as_str() == "gfx.catchup.fallback" && diag.detail.ends_with("readback")),
        "{:?}",
        scene.state.diag.diagnostics()
    );
    failing.set(false);
    let painted = scene
        .state
        .processed_layer_pixels(&layer_id("B"))
        .expect("the retry paints the text");
    assert_eq!(
        painted.get().rgba,
        [255, 0, 0, 255],
        "the text lands on the read-back gpu pixels"
    );
    assert_eq!(
        readbacks.get(),
        2,
        "the failed read and the retry each reached the sink once"
    );
    scene
        .state
        .processed_layer_pixels(&layer_id("B"))
        .expect("the painted text is cached once the read succeeded");
    assert_eq!(readbacks.get(), 2, "the cache hit does not read back again");
}
