use yu_engine::capture::GfxCapture;
use yu_format::Codec;
use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::LayerCapture;
use yu_gfx::SizeU32;
use yu_gfx::Viewport;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_render::soft::TextureStore;
use yu_vfs::MemSource;
use yu_vfs::SharedMem;

use crate::arg;
use crate::call;
use crate::glyph_helpers::PAPER;
use crate::glyph_helpers::glyph_store;
use crate::pending_ea::ea_canvas;
use crate::screen_copy_table;

#[test]
pub(super) fn cgact_size_wins_regardless_of_parameter_order() {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(4, 4)));
    for ev in [
        ea_canvas(&table, b"page"),
        call(
            1,
            "CGACT",
            vec![
                arg(&table, "CGACT", "ID", Value::Str(b"page".to_vec())),
                arg(&table, "CGACT", "RECTPAINT3", Value::Int(1)),
                arg(&table, "CGACT", "SET", Value::Int(0xff0c2436)),
            ],
        ),
        call(
            1,
            "CGACT",
            vec![
                arg(&table, "CGACT", "ID", Value::Str(b"page".to_vec())),
                arg(&table, "CGACT", "RECTPAINT3", Value::Int(1)),
                arg(&table, "CGACT", "MEIDO", Value::Int(1)),
                arg(&table, "CGACT", "SIZE", Value::Int(1)),
                arg(&table, "CGACT", "SX", Value::Int(4)),
                arg(&table, "CGACT", "SY", Value::Int(4)),
                arg(&table, "CGACT", "SET", Value::Int(0xff000000)),
            ],
        ),
    ] {
        gfx.on_event(&ev);
    }
    let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
    let image = capture.capture(&gfx, b"page").unwrap().unwrap();
    assert_eq!((image.width, image.height), (4, 4));
    assert_eq!(image.rgba, PAPER.repeat(16));
    assert!(!gfx.diagnostics().iter().any(|diag| diag.severity == "Unimplemented"));
}

#[test]
pub(super) fn cgact_meido_wins_over_rectpaint() {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
    for ev in [
        ea_canvas(&table, b"page"),
        call(
            1,
            "CGACT",
            vec![
                arg(&table, "CGACT", "ID", Value::Str(b"page".to_vec())),
                arg(&table, "CGACT", "RECTPAINT3", Value::Int(1)),
                arg(&table, "CGACT", "MEIDO", Value::Int(1)),
                arg(&table, "CGACT", "SET", Value::Int(0)),
            ],
        ),
    ] {
        gfx.on_event(&ev);
    }
    assert!(gfx.images().len() <= 1);
    assert!(
        gfx.images()
            .iter()
            .all(|op| op.action == yu_gfx::ImageAction::Other("meido"))
    );
    let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
    let image = capture.capture(&gfx, b"page").unwrap().unwrap();
    let mut expected = [0, 0, 0, 255].repeat(6);
    expected[..4].copy_from_slice(&[0, 0, 0, 0]);
    assert_eq!(image.rgba, expected);
}

#[test]
pub(super) fn deferred_image_ops_execute_when_their_asset_arrives() {
    let table = screen_copy_table();
    let pixels: Vec<u8> = (0..4u8).flat_map(|n| [n * 3, n * 5, n * 7, 255]).collect();
    let cg = |key, value| arg(&table, "CG", key, value);
    let act = |key, value| arg(&table, "CGACT", key, value);
    let id = |name: &[u8]| Value::Str(name.to_vec());
    let setup = |gfx: &mut GfxState, frame: u64| {
        for ev in [
            VmEvent::FrameStart { frame },
            call(
                1,
                "CG",
                vec![
                    cg("ID", id(b"late")),
                    cg("Z", Value::Int(0)),
                    cg("FILE", id(b"late.png")),
                ],
            ),
            call(
                1,
                "CG",
                vec![
                    cg("ID", id(b"never")),
                    cg("Z", Value::Int(0)),
                    cg("FILE", id(b"never.png")),
                ],
            ),
            call(
                1,
                "CG",
                vec![
                    cg("ID", id(b"scaled")),
                    cg("Z", Value::Int(0)),
                    cg("FILE", Value::Str(Vec::new())),
                    cg("SX", Value::Int(1)),
                    cg("SY", Value::Int(1)),
                ],
            ),
            call(
                1,
                "CG",
                vec![
                    cg("ID", id(b"blocked")),
                    cg("Z", Value::Int(0)),
                    cg("FILE", Value::Str(Vec::new())),
                    cg("SX", Value::Int(1)),
                    cg("SY", Value::Int(1)),
                ],
            ),
            call(
                1,
                "CGACT",
                vec![
                    act("ID", id(b"late")),
                    act("ID2", id(b"scaled")),
                    act("SIZE", Value::Int(1)),
                    act("SX", Value::Int(4)),
                    act("SY", Value::Int(4)),
                ],
            ),
            call(
                1,
                "CGACT",
                vec![
                    act("ID", id(b"never")),
                    act("ID2", id(b"blocked")),
                    act("SIZE", Value::Int(1)),
                    act("SX", Value::Int(4)),
                    act("SY", Value::Int(4)),
                ],
            ),
            call(
                1,
                "CGACT",
                vec![
                    act("ID", id(b"blocked")),
                    act("RECTPAINT3", Value::Int(1)),
                    act("SET", Value::Int(0xff102030)),
                ],
            ),
        ] {
            gfx.on_event(&ev);
        }
    };
    let mut reference = TextureStore::new(Box::new(MemSource::new(Codec::Cp932)), Codec::Cp932, Vec::new());
    reference.insert_rgba(b"late.png", 2, 2, pixels.clone());
    reference.insert_rgba(b"never.png", 2, 2, pixels.clone());
    let mut ready = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(8, 8)));
    ready.set_resident_assets(reference.resident_assets());
    ready.set_asset_size(b"late.png", SizeU32 { width: 2, height: 2 });
    ready.set_asset_size(b"never.png", SizeU32 { width: 2, height: 2 });
    setup(&mut ready, 1);
    assert!(ready.images().is_empty(), "every operation baked at command time");
    let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
    let expected = capture.capture(&ready, b"scaled").unwrap().unwrap();

    let mut store = TextureStore::new(Box::new(MemSource::new(Codec::Cp932)), Codec::Cp932, Vec::new());
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(8, 8)));
    gfx.set_resident_assets(store.resident_assets());
    setup(&mut gfx, 1);
    assert_eq!(gfx.images().len(), 3, "all three operations wait for pixels");
    assert!(matches!(
        gfx.layer(&yu_gfx::path::normalize(b"scaled", None, false).path)
            .unwrap()
            .texture,
        yu_gfx::TextureRef::SolidBlack1x1
    ));

    store.insert_rgba(b"late.png", 2, 2, pixels.clone());
    gfx.set_asset_size(b"late.png", SizeU32 { width: 2, height: 2 });
    for ev in [VmEvent::FrameStart { frame: 2 }, VmEvent::FrameEnd { frame: 2 }] {
        gfx.on_event(&ev);
    }
    let waiting = gfx.images();
    assert_eq!(waiting.len(), 2);
    assert_eq!(waiting[0].source, yu_gfx::path::normalize(b"never", None, false).path);
    assert!(waiting[0].action.is_scale());
    assert_eq!(waiting[1].action, yu_gfx::ImageAction::RectPaint3);
    assert_eq!(waiting[1].source, yu_gfx::path::normalize(b"blocked", None, false).path);
    let got = capture.capture(&gfx, b"scaled").unwrap().unwrap();
    assert_eq!((got.width, got.height), (expected.width, expected.height));
    assert_eq!(
        got.rgba, expected.rgba,
        "the retried operation is the command-time result"
    );
    assert!(matches!(
        gfx.layer(&yu_gfx::path::normalize(b"blocked", None, false).path)
            .unwrap()
            .texture,
        yu_gfx::TextureRef::SolidBlack1x1
    ));

    store.insert_rgba(b"never.png", 2, 2, pixels.clone());
    gfx.set_asset_size(b"never.png", SizeU32 { width: 2, height: 2 });
    for ev in [VmEvent::FrameStart { frame: 3 }, VmEvent::FrameEnd { frame: 3 }] {
        gfx.on_event(&ev);
    }
    assert!(gfx.images().is_empty());
    let got = capture.capture(&gfx, b"blocked").unwrap().unwrap();
    let want = capture.capture(&ready, b"blocked").unwrap().unwrap();
    assert_eq!(got.rgba, want.rgba);
}
