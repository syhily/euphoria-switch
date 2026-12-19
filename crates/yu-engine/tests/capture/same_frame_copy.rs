use yu_engine::capture::GfxCapture;
use yu_format::Codec;
use yu_gfx::LayerCapture;
use yu_gfx::Op;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_render::soft::SoftRenderer;
use yu_render::soft::Surface;
use yu_render::soft::TextureStore;
use yu_vfs::MemSource;
use yu_vfs::SharedMem;

use crate::arg;
use crate::call;
use crate::screen_copy_table;
use crate::solid_canvas::same_frame_copies;

#[test]
pub(super) fn same_frame_copy_freezes_each_paint_for_save_before_render() {
    let (gfx, _) = same_frame_copies(true);
    let store = TextureStore::new(Box::new(MemSource::new(Codec::Cp932)), Codec::Cp932, Vec::new());
    let mut capture = GfxCapture::new(store, SharedMem::new(Codec::Cp932));
    for (id, expected) in [
        (b"red".as_slice(), [255, 0, 0, 255]),
        (b"blue", [0, 0, 255, 255]),
        (b"source", [0, 255, 0, 255]),
    ] {
        let image = capture.capture(&gfx, id).unwrap().unwrap();
        assert_eq!(image.rgba, expected, "SAVE ID={id:?}");
    }
    assert!(gfx.images().is_empty(), "solid fills must not be replayed");
    assert!(gfx.copies().is_empty(), "frozen surfaces must bypass the COPY log");
    assert!(
        gfx.frame()
            .passes
            .iter()
            .flat_map(|pass| &pass.ops)
            .all(|op| !matches!(op, Op::Copy(_)))
    );
}

#[test]
pub(super) fn frozen_copy_chain_survives_self_copy_and_releases_dead_versions() {
    let (mut gfx, [red, blue]) = same_frame_copies(false);
    let first = gfx.frame();
    let table = screen_copy_table();
    let copy = |src: &[u8], dest: &[u8], x| {
        call(
            2,
            "CGACT",
            vec![
                arg(&table, "CGACT", "ID", Value::Str(src.to_vec())),
                arg(&table, "CGACT", "ID2", Value::Str(dest.to_vec())),
                arg(&table, "CGACT", "COPY2", Value::Int(1)),
                arg(&table, "CGACT", "X", Value::Int(x)),
            ],
        )
    };
    let end = |frame, name: &[u8]| {
        call(
            frame,
            "CGEND",
            vec![arg(&table, "CGEND", "ID", Value::Str(name.to_vec()))],
        )
    };
    for ev in [
        VmEvent::FrameStart { frame: 2 },
        copy(b"red", b"red", 0),
        copy(b"red", b"child", 0),
        copy(b"blue", b"blank", 1),
        end(2, b"red"),
        end(2, b"blue"),
        end(2, b"source"),
        VmEvent::FrameEnd { frame: 2 },
    ] {
        gfx.on_event(&ev);
    }
    let second = gfx.frame();
    assert!(gfx.copies().is_empty());
    assert_eq!(second.frozen_pixels.len(), 2);
    assert_eq!(gfx.frozen_surface(red), None);
    assert_eq!(gfx.frozen_surface(blue), None);
    assert_eq!(Surface::from_frozen(&first.frozen_pixels[&red]).rgba, [255, 0, 0, 255]);
    assert_eq!(Surface::from_frozen(&first.frozen_pixels[&blue]).rgba, [0, 0, 255, 255]);
    let pixel = |name| {
        gfx.layer_fill(&yu_gfx::path::normalize(name, None, false).path)
            .map(|fill| fill.rgba)
    };
    assert_eq!(pixel(b"child"), Some([255, 0, 0, 255]));
    assert_eq!(pixel(b"blank"), Some([0, 0, 255, 255]));
    for ev in [
        VmEvent::FrameStart { frame: 3 },
        call(
            3,
            "CGACT",
            vec![
                arg(&table, "CGACT", "ID", Value::Str(b"child".to_vec())),
                arg(&table, "CGACT", "ID2", Value::Str(b"blank".to_vec())),
                arg(&table, "CGACT", "SWAP2", Value::Int(1)),
            ],
        ),
        VmEvent::FrameEnd { frame: 3 },
    ] {
        gfx.on_event(&ev);
    }
    assert_eq!(
        gfx.layer_fill(&yu_gfx::path::normalize(b"blank", None, false).path)
            .map(|fill| fill.rgba),
        Some([255, 0, 0, 255])
    );
    for ev in [
        VmEvent::FrameStart { frame: 4 },
        end(4, b"child"),
        end(4, b"blank"),
        VmEvent::FrameEnd { frame: 4 },
    ] {
        gfx.on_event(&ev);
    }
    assert!(gfx.frame().frozen_pixels.is_empty());
    assert_eq!(gfx.snapshot_meta_len(), (0, 0));
}

#[test]
pub(super) fn same_frame_copy_freezes_each_paint_soft() {
    for recreate in [false, true] {
        let (gfx, [red, blue]) = same_frame_copies(recreate);
        let frame = gfx.frame();
        let mut renderer = SoftRenderer::new(TextureStore::new(
            Box::new(MemSource::new(Codec::Cp932)),
            Codec::Cp932,
            vec![],
        ));
        renderer.render_frame(&frame);
        assert_eq!(
            renderer.snapshot_surface(red).unwrap().rgba,
            [255, 0, 0, 255],
            "red, recreate={recreate}"
        );
        assert_eq!(
            renderer.snapshot_surface(blue).unwrap().rgba,
            [0, 0, 255, 255],
            "blue, recreate={recreate}"
        );
    }
}

#[test]
pub(super) fn same_frame_copy_freezes_each_paint_gpu() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    for recreate in [false, true] {
        let (gfx, [red, blue]) = same_frame_copies(recreate);
        let frame = gfx.frame();
        let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
            TextureStore::new(Box::new(MemSource::new(Codec::Cp932)), Codec::Cp932, vec![]),
            yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
        )
        .unwrap();
        renderer.render_frame_streaming(&frame).unwrap();
        assert_eq!(
            renderer.read_snapshot(red).unwrap().rgba,
            [255, 0, 0, 255],
            "red, recreate={recreate}"
        );
        assert_eq!(
            renderer.read_snapshot(blue).unwrap().rgba,
            [0, 0, 255, 255],
            "blue, recreate={recreate}"
        );
    }
}
