use yu_engine::capture::GfxCapture;
use yu_format::Codec;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;
use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::LayerCapture;
use yu_gfx::TextureRef;
use yu_gfx::Viewport;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_render::soft::TextureStore;
use yu_vfs::SharedMem;

use crate::arg;
use crate::call;
use crate::glyph_helpers::INK;
use crate::glyph_helpers::OTHER;
use crate::glyph_helpers::PAPER;
use crate::glyph_helpers::cold_glyph_source;
use crate::glyph_helpers::glyph_store;
use crate::screen_copy_table;

pub(super) fn frozen_image_glyph(
    store: &mut TextureStore,
    base: &str,
    copy: &str,
) -> (CompositorFrame, CopyId, Vec<u8>) {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
    let pixels = [INK, [0; 4], [220, 180, 40, 128], INK].concat();
    let cold = if store.resident(b"glyph") {
        store.insert_rgba(b"glyph", 2, 2, pixels);
        None
    } else {
        let source = cold_glyph_source(b"glyph.png", pixels);
        assert_eq!(source.0.borrow().soft.textures().decoded_count(), 0);
        source.connect_glyph_loader(&mut gfx);
        Some(source)
    };
    gfx.set_resident_assets(store.resident_assets());
    let create = |id: &[u8], file: &[u8]| {
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(id.to_vec())),
                arg(&table, "CG", "Z", Value::Int(0)),
                arg(&table, "CG", "FILE", Value::Str(file.to_vec())),
                arg(&table, "CG", "E", Value::Int(0)),
            ],
        )
    };
    let act = |key, value| arg(&table, "CGACT", key, value);
    let id = |name: &[u8]| act("ID", Value::Str(name.to_vec()));
    let dest = |name: &[u8]| act("ID2", Value::Str(name.to_vec()));
    for ev in [
        VmEvent::FrameStart { frame: 1 },
        create(b"font", b"glyph"),
        create(b"src", b"patch"),
    ] {
        gfx.on_event(&ev);
    }
    match base {
        "fill" => {
            for ev in [
                call(
                    1,
                    "CG",
                    vec![
                        arg(&table, "CG", "ID", Value::Str(b"src".to_vec())),
                        arg(&table, "CG", "Z", Value::Int(0)),
                        arg(&table, "CG", "FILE", Value::Str(Vec::new())),
                        arg(&table, "CG", "SX", Value::Int(3)),
                        arg(&table, "CG", "SY", Value::Int(2)),
                    ],
                ),
                call(
                    1,
                    "CGACT",
                    vec![
                        id(b"src"),
                        act("RECTPAINT3", Value::Int(1)),
                        act("SET", Value::Int(0xff0c2436)),
                    ],
                ),
            ] {
                gfx.on_event(&ev);
            }
        }
        "snapshot" => {
            for ev in [
                create(b"bg", b"patch"),
                call(1, "CGACT", vec![id(b"bg"), dest(b"src"), act("COPY2", Value::Int(1))]),
            ] {
                gfx.on_event(&ev);
            }
        }
        "asset" => {}
        _ => unreachable!(),
    }
    gfx.on_event(
        &(call(
            1,
            "CGACT",
            vec![
                id(b"font"),
                act("MEIDO", Value::Int(1)),
                act("SET", Value::Int(0x4080ff)),
            ],
        )),
    );
    if let Some(source) = &cold {
        assert_eq!(source.0.borrow().soft.textures().decoded_count(), 1);
    }
    assert!(gfx.copies().is_empty() && gfx.images().is_empty());
    store.insert_rgba(b"glyph", 2, 2, OTHER.repeat(4));
    for ev in [
        call(
            1,
            "CGACT",
            vec![
                id(b"font"),
                dest(b"src"),
                act("MERGE", Value::Int(1)),
                act("X", Value::Int(1)),
            ],
        ),
        call(1, "CGACT", vec![id(b"src"), dest(b"saved"), act(copy, Value::Int(1))]),
    ] {
        gfx.on_event(&ev);
    }
    let ink = [110, 180, 253, 255];
    let half = [61, 108, 154, 255];
    let expected = [PAPER, ink, PAPER, PAPER, half, ink].concat();
    let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
    assert_eq!(capture.capture(&gfx, b"src").unwrap().unwrap().rgba, expected);
    gfx.on_event(&(call(1, "CGACT", vec![id(b"font"), dest(b"src"), act("MERGE", Value::Int(1))])));
    assert_eq!(
        capture.capture(&gfx, b"src").unwrap().unwrap().rgba,
        [ink, ink, PAPER, half, ink, ink].concat()
    );
    let transparent = if cold.is_some() {
        [64, 128, 254, 0]
    } else {
        [0, 0, 253, 0]
    };
    assert_eq!(
        capture.capture(&gfx, b"font").unwrap().unwrap().rgba,
        [ink, transparent, [110, 180, 253, 128], ink].concat()
    );
    for ev in [
        create(b"font", b"glyph"),
        call(
            1,
            "CGACT",
            vec![
                id(b"font"),
                act("MEIDO", Value::Int(1)),
                act("SET", Value::Int(0x808080)),
            ],
        ),
        call(
            1,
            "CGACT",
            vec![
                id(b"font"),
                dest(b"src"),
                act("MERGE2", Value::Int(1)),
                act("X", Value::Int(1)),
            ],
        ),
    ] {
        gfx.on_event(&ev);
    }
    assert_eq!(
        capture.capture(&gfx, b"src").unwrap().unwrap().rgba,
        [ink, OTHER, OTHER, half, OTHER, OTHER].concat()
    );
    for ev in [
        call(
            1,
            "CGACT",
            vec![id(b"src"), act("RECTPAINT3", Value::Int(1)), act("SET", Value::Int(0))],
        ),
        call(1, "CGACT", vec![id(b"font"), dest(b"src"), act("MERGE", Value::Int(1))]),
    ] {
        gfx.on_event(&ev);
    }
    assert_eq!(
        capture.capture(&gfx, b"src").unwrap().unwrap().rgba,
        [OTHER, OTHER, [0; 4], OTHER, OTHER, [0; 4]].concat()
    );
    assert!(gfx.copies().is_empty() && gfx.images().is_empty());
    for name in [b"src".as_slice(), b"font"] {
        gfx.on_event(&(call(1, "CGEND", vec![arg(&table, "CGEND", "ID", Value::Str(name.to_vec()))])));
    }
    store.insert_rgba(b"glyph", 2, 2, OTHER.repeat(4));
    store.insert_rgba(b"patch", 3, 2, OTHER.repeat(6));
    for ev in [create(b"src", b"other"), VmEvent::FrameEnd { frame: 1 }] {
        gfx.on_event(&ev);
    }
    assert_eq!(capture.capture(&gfx, b"saved").unwrap().unwrap().rgba, expected);
    assert!(gfx.copies().is_empty() && gfx.images().is_empty());
    let saved = gfx.layer(&yu_gfx::path::normalize(b"saved", None, false).path).unwrap();
    let TextureRef::Snapshot(copy_id) = saved.texture else {
        panic!("expected glyph snapshot")
    };
    let frame = gfx.frame();
    assert_eq!(frame.frozen_pixels.len(), 1, "only the saved glyph copy should survive");
    (frame, copy_id, expected)
}
