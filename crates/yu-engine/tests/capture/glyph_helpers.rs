use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use yu_engine::capture::GfxCapture;
use yu_engine::capture::SharedCapture;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;
use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::SizeU32;
use yu_gfx::TextureRef;
use yu_gfx::Viewport;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_test_support::soft::Surface;
use yu_test_support::soft::TextureStore;
use yu_test_support::soft::png;
use yu_vfs::MemSource;

use crate::arg;
use crate::call;
use crate::screen_copy_table;
use crate::screen_crop::patch_store;

pub(super) const INK: [u8; 4] = [220, 180, 40, 255];
pub(super) const PAPER: [u8; 4] = [12, 36, 54, 255];
pub(super) const OTHER: [u8; 4] = [70, 40, 120, 255];

pub(super) fn glyph_store() -> TextureStore {
    let mut store = patch_store(&Surface::new(3, 2, PAPER));
    store.insert_rgba(b"other", 3, 2, OTHER.repeat(6));
    store.insert_rgba(b"glyph", 2, 2, [INK, [0; 4], INK, INK].concat());
    store
}

pub(super) fn check_glyph_copy(
    base: &str,
    mut render: impl FnMut(&CompositorFrame, CopyId) -> (Arc<Surface>, Surface),
) {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
    crate::attach_store(&mut gfx, glyph_store());
    for key in [b"patch", b"other", b"glyph"] {
        gfx.set_asset_size(
            key,
            SizeU32 {
                width: if key == b"glyph" { 2 } else { 3 },
                height: 2,
            },
        );
    }
    let create = |frame, id: &[u8], file: &[u8], visible| {
        call(
            frame,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(id.to_vec())),
                arg(&table, "CG", "Z", Value::Int(0)),
                arg(&table, "CG", "FILE", Value::Str(file.to_vec())),
                arg(&table, "CG", "E", Value::Int(visible)),
            ],
        )
    };
    let act = |key, value| arg(&table, "CGACT", key, value);
    let draw = |frame, x| {
        call(
            frame,
            "CGACT",
            vec![
                act("ID", Value::Str(b"font".to_vec())),
                act("ID2", Value::Str(b"src".to_vec())),
                act("MERGE", Value::Int(1)),
                act("X", Value::Int(x)),
            ],
        )
    };
    let remove = |frame| {
        call(
            frame,
            "CGEND",
            vec![arg(&table, "CGEND", "ID", Value::Str(b"src".to_vec()))],
        )
    };
    for ev in [
        VmEvent::FrameStart { frame: 1 },
        create(1, b"font", b"glyph", 0),
        create(1, b"saved", b"other", 0),
    ] {
        gfx.on_event(&ev);
    }
    if base == "asset" {
        gfx.on_event(&(create(1, b"src", b"patch", 1)));
    } else {
        let id = if base == "snapshot" { b"bg".as_slice() } else { b"src" };
        for ev in [
            call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(id.to_vec())),
                    arg(&table, "CG", "Z", Value::Int(0)),
                    arg(&table, "CG", "FILE", Value::Str(Vec::new())),
                    arg(&table, "CG", "SX", Value::Int(3)),
                    arg(&table, "CG", "SY", Value::Int(2)),
                    arg(&table, "CG", "E", Value::Int(i64::from(base == "fill"))),
                ],
            ),
            call(
                1,
                "CGACT",
                vec![
                    act("ID", Value::Str(id.to_vec())),
                    act("RECTPAINT3", Value::Int(1)),
                    act("SET", Value::Int(0xff0c2436)),
                ],
            ),
        ] {
            gfx.on_event(&ev);
        }
        if base == "snapshot" {
            for ev in [
                create(1, b"src", b"other", 1),
                call(
                    1,
                    "CGACT",
                    vec![
                        act("ID", Value::Str(id.to_vec())),
                        act("ID2", Value::Str(b"src".to_vec())),
                        act("COPY2", Value::Int(1)),
                    ],
                ),
            ] {
                gfx.on_event(&ev);
            }
        }
    }
    for ev in [
        call(
            1,
            "CGACT",
            vec![
                act("ID", Value::Str(b"font".to_vec())),
                act("MEIDO", Value::Int(1)),
                act("SET", Value::Int(0x808080)),
            ],
        ),
        draw(1, 0),
        call(
            1,
            "CGACT",
            vec![
                act("ID", Value::Str(b"src".to_vec())),
                act("ID2", Value::Str(b"saved".to_vec())),
                act("COPY2", Value::Int(1)),
            ],
        ),
        VmEvent::FrameEnd { frame: 1 },
    ] {
        gfx.on_event(&ev);
    }
    let TextureRef::Snapshot(id) = gfx
        .tree
        .layer(&yu_gfx::path::normalize(b"saved", None, false).path)
        .unwrap()
        .texture
    else {
        panic!("expected the frozen copy")
    };
    let original = [INK, PAPER, PAPER, INK, INK, PAPER];
    let mut composite = Vec::new();
    if base == "asset" {
        composite.extend(original);
    } else {
        let mut mm3 = [0; 4];
        for (row, cells) in [[INK, PAPER, PAPER], [INK, INK, PAPER]].iter().enumerate() {
            let mut kernel =
                yu_gfx::surface::kernels::RowKernel::new(yu_gfx::BlendMode::Normal, 256, true, row * 3 * 4, 3)
                    .with_mm3(mm3);
            for colour in cells {
                composite.push(kernel.blend(OTHER, *colour));
            }
            mm3 = kernel.mm3();
        }
    }
    for (frame, expected) in [
        (1, composite),
        (2, vec![OTHER, INK, OTHER, OTHER, INK, INK]),
        (3, vec![OTHER; 6]),
    ] {
        if frame > 1 {
            for ev in [
                VmEvent::FrameStart { frame },
                remove(frame),
                create(frame, b"src", b"other", 1),
            ] {
                gfx.on_event(&ev);
            }
            if frame == 2 {
                gfx.on_event(&(draw(frame, 1)));
            }
            gfx.on_event(&(VmEvent::FrameEnd { frame }));
        }
        let (screen, saved) = render(&gfx.frame(), id);
        let colours: Vec<u8> = expected.iter().flat_map(|px| [px[0], px[1], px[2], 255]).collect();
        if screen.rgba != colours {
            let src = yu_gfx::path::normalize(b"src", None, false).path;
            eprintln!(
                "DBG base={base} frame={frame} src_tex={:?} src_surface={:?} diags={:?} pending={}",
                gfx.tree.nodes.get(&src).map(|n| n.layer.texture.clone()),
                gfx.layer_surface(&src).map(|s| s.to_texture().rgba),
                gfx.diag.diagnostics(),
                gfx.surfaces.pending_op_count()
            );
        }
        assert_eq!(screen.rgba, colours, "text base {base} frame {frame}");
        assert_eq!(saved.rgba, original.concat(), "frozen text {base} frame {frame}");
    }
}

pub(super) fn cold_glyph_source(path: &[u8], pixels: Vec<u8>) -> SharedCapture {
    cold_sheet_source(
        path,
        Surface {
            width: 2,
            height: 2,
            rgba: pixels,
        },
    )
}

pub(super) fn cold_sheet_source(path: &[u8], image: Surface) -> SharedCapture {
    let mut source = MemSource::new();
    source.insert(path, png::png_bytes(&image).unwrap()).unwrap();
    let store = TextureStore::new(Box::new(source), vec![yu_gfx::ImageFormat::Png]);
    SharedCapture(Rc::new(RefCell::new(GfxCapture::new(store))))
}
