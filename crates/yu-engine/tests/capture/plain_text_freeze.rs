use std::sync::Arc;

use yu_engine::capture::GfxCapture;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;
use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::LayerCapture;
use yu_gfx::TextureRef;
use yu_gfx::Viewport;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_vfs::SharedMem;

use crate::arg;
use crate::call;
use crate::glyph_helpers::INK;
use crate::glyph_helpers::OTHER;
use crate::glyph_helpers::PAPER;
use crate::glyph_helpers::glyph_store;
use crate::screen_copy_table;

pub(super) fn frozen_plain_text(copy: &str) -> (CompositorFrame, CopyId, Vec<u8>) {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
    gfx.set_text_rasterizer(|request| {
        let yu_gfx::state::TextPaintRequest::Draw(draw) = request else {
            return None;
        };
        assert!(draw.image.is_none());
        let pixel = match draw.bytes.as_slice() {
            b"A" => [230, 50, 90, 128],
            b"B" => OTHER,
            _ => return None,
        };
        let placement = yu_render::core::GlyphPlacement {
            x: draw.x as i32,
            y: draw.y as i32,
            blend: false,
            mask: None,
            image: Arc::new(yu_font::GlyphImage {
                width: 2,
                height: 2,
                left: 0,
                top: 0,
                advance: 512,
                rgba: [pixel, [0; 4], INK, pixel].concat(),
            }),
        };
        Some(yu_engine::engine::text_paint(vec![placement]))
    });
    let cg = |name, value| arg(&table, "CG", name, value);
    let act = |name, value| arg(&table, "CGACT", name, value);
    let src = || act("ID", Value::Str(b"src".to_vec()));
    let base = || {
        call(
            1,
            "CG",
            vec![
                cg("ID", Value::Str(b"src".to_vec())),
                cg("E", Value::Int(0)),
                cg("Z", Value::Int(0)),
                cg("FILE", Value::Str(vec![])),
                cg("SX", Value::Int(3)),
                cg("SY", Value::Int(2)),
            ],
        )
    };
    let fill = || {
        call(
            1,
            "CGACT",
            vec![
                src(),
                act("RECTPAINT3", Value::Int(1)),
                act("SET", Value::Int(0xff0c2436)),
            ],
        )
    };
    let text = |byte| {
        call(
            1,
            "CGACT",
            vec![
                src(),
                act("TEXT", Value::Int(1)),
                act("SETSTR", Value::Str(vec![byte])),
                act("X", Value::Int(1)),
            ],
        )
    };
    for ev in [VmEvent::FrameStart { frame: 1 }, base(), fill(), text(b'A')] {
        gfx.on_event(&ev);
    }
    let half = [230, 50, 90, 128];
    let expected = [PAPER, half, [0; 4], PAPER, INK, half].concat();
    let mut capture = GfxCapture::new(glyph_store(), SharedMem::new());
    assert_eq!(capture.capture(&gfx, b"src").unwrap().unwrap().rgba, expected);
    for ev in [
        call(
            1,
            "CGACT",
            vec![
                src(),
                act("ID2", Value::Str(b"saved".to_vec())),
                act(copy, Value::Int(1)),
            ],
        ),
        text(b'B'),
    ] {
        gfx.on_event(&ev);
    }
    let middle = [PAPER, OTHER, [0; 4], PAPER, INK, OTHER].concat();
    assert_eq!(capture.capture(&gfx, b"src").unwrap().unwrap().rgba, middle);
    for ev in [
        call(
            1,
            "CGACT",
            vec![
                src(),
                act("ID2", Value::Str(b"middle".to_vec())),
                act(copy, Value::Int(1)),
            ],
        ),
        text(b'A'),
    ] {
        gfx.on_event(&ev);
    }
    assert_eq!(capture.capture(&gfx, b"src").unwrap().unwrap().rgba, expected);
    assert_eq!(capture.capture(&gfx, b"middle").unwrap().unwrap().rgba, middle);
    assert!(gfx.frame().text_draws.is_empty());
    assert_eq!(capture.capture(&gfx, b"saved").unwrap().unwrap().rgba, expected);
    for ev in [
        call(
            1,
            "CGEND",
            vec![arg(&table, "CGEND", "ID", Value::Str(b"src".to_vec()))],
        ),
        base(),
        fill(),
        text(b'B'),
        VmEvent::FrameEnd { frame: 1 },
    ] {
        gfx.on_event(&ev);
    }
    assert_eq!(capture.capture(&gfx, b"saved").unwrap().unwrap().rgba, expected);
    assert!(gfx.copies().is_empty() && gfx.images().is_empty());
    let saved = gfx.layer(&yu_gfx::path::normalize(b"saved", None, false).path).unwrap();
    let TextureRef::Snapshot(id) = saved.texture else {
        panic!("missing frozen text")
    };
    (gfx.frame(), id, expected)
}
