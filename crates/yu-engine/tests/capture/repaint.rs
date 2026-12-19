use yu_engine::capture::GfxCapture;
use yu_format::Codec;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;
use yu_gfx::GfxState;
use yu_gfx::LayerCapture;
use yu_gfx::TextureRef;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_render::soft::SoftRenderer;
use yu_render::soft::Surface;
use yu_render::soft::TextureStore;
use yu_vfs::SharedMem;

use crate::arg;
use crate::call;
use crate::glyph_helpers::glyph_store;
use crate::resident_copy::resident_crop_chain;
use crate::resident_copy::resident_crop_expected;
use crate::screen_copy_table;

pub(super) fn repaint_crop(store: &mut TextureStore) -> (CompositorFrame, GfxState, [CopyId; 3]) {
    let (mut gfx, [old, _, _]) = resident_crop_chain(store);
    let before = gfx.frame();
    let table = screen_copy_table();
    let act = |key, value| arg(&table, "CGACT", key, value);
    let write = |action, color| {
        call(
            2,
            "CGACT",
            vec![
                act("ID", Value::Str(b"left".to_vec())),
                act(action, Value::Int(1)),
                act("SET", Value::Int(color)),
            ],
        )
    };
    let copy = |dest: &[u8]| {
        call(
            2,
            "CGACT",
            vec![
                act("ID", Value::Str(b"left".to_vec())),
                act("ID2", Value::Str(dest.to_vec())),
                act("COPY2", Value::Int(1)),
            ],
        )
    };
    gfx.consume_events(&[
        VmEvent::FrameStart { frame: 2 },
        copy(b"original"),
        write("RECTPAINT", 0x102030),
        copy(b"opaque"),
        write("RECTPAINT2", 64),
        copy(b"faded"),
        write("RECTPAINT3", 0x80402010),
        VmEvent::FrameEnd { frame: 2 },
    ]);
    let ids = [b"original".as_slice(), b"opaque", b"faded"].map(|name| {
        let layer = gfx.layer(&yu_gfx::path::normalize(name, None, false).path).unwrap();
        let TextureRef::Snapshot(id) = layer.texture else {
            panic!("snapshot")
        };
        id
    });
    assert_eq!(
        Surface::from_frozen(&before.frozen_pixels[&old]).rgba,
        resident_crop_expected()[0]
    );
    (before, gfx, ids)
}

pub(super) fn repaint_expected() -> [Vec<u8>; 3] {
    [
        resident_crop_expected()[0].clone(),
        [16, 32, 48, 255].repeat(4),
        [16, 32, 48, 64].repeat(4),
    ]
}

pub(super) fn partial_repaint(store: &mut TextureStore) -> (GfxState, [CopyId; 3]) {
    let (mut gfx, _) = resident_crop_chain(store);
    let table = screen_copy_table();
    let act = |key, value| arg(&table, "CGACT", key, value);
    let write = |kind, color, rect: Option<[i64; 4]>| {
        let mut args = vec![
            act("ID", Value::Str(b"left".to_vec())),
            act(kind, Value::Int(1)),
            act("SET", Value::Int(color)),
        ];
        if let Some(rect) = rect {
            for (name, value) in ["X", "Y", "X2", "Y2"].into_iter().zip(rect) {
                args.push(act(name, Value::Int(value)));
            }
        }
        call(2, "CGACT", args)
    };
    let copy = |key: &[u8]| {
        call(
            2,
            "CGACT",
            vec![
                act("ID", Value::Str(b"left".to_vec())),
                act("ID2", Value::Str(key.to_vec())),
                act("COPY2", Value::Int(1)),
            ],
        )
    };
    gfx.consume_events(&[
        VmEvent::FrameStart { frame: 2 },
        copy(b"before"),
        write("RECTPAINT2", 96, None),
        copy(b"alpha"),
        write("RECTPAINT", 0x112233, Some([-1, 0, 0, 0])),
        write("RECTPAINT3", 0x80402010, Some([1, 1, 5, 2])),
        write("RECTPAINT2", 0, Some([1, 0, 1, 0])),
        VmEvent::FrameEnd { frame: 2 },
    ]);
    let ids = [b"before".as_slice(), b"alpha", b"left"].map(|key| {
        let layer = gfx.layer(&yu_gfx::path::normalize(key, None, false).path).unwrap();
        let TextureRef::Snapshot(id) = layer.texture else {
            panic!("snapshot")
        };
        id
    });
    (gfx, ids)
}

pub(super) fn partial_expected() -> [Vec<u8>; 3] {
    [
        resident_crop_expected()[0].clone(),
        [
            [220, 180, 40, 96],
            [70, 40, 120, 96],
            [12, 36, 54, 96],
            [220, 180, 40, 96],
        ]
        .concat(),
        [[17, 34, 51, 255], [70, 40, 120, 0], [12, 36, 54, 96], [64, 32, 16, 128]].concat(),
    ]
}

#[test]
pub(super) fn partial_repaint_save_and_soft() {
    let mut store = glyph_store();
    let (gfx, ids) = partial_repaint(&mut store);
    let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
    let mut renderer = SoftRenderer::new(store);
    for (key, expected) in [b"before".as_slice(), b"alpha", b"left"]
        .into_iter()
        .zip(partial_expected())
    {
        assert_eq!(capture.capture(&gfx, key).unwrap().unwrap().rgba, expected);
    }
    assert!(gfx.images().is_empty() && gfx.copies().is_empty());
    renderer.render_frame(&gfx.frame());
    for (id, expected) in ids.into_iter().zip(partial_expected()) {
        assert_eq!(renderer.snapshot_surface(id).unwrap().rgba, expected);
    }
}

#[test]
pub(super) fn partial_repaint_gpu() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let mut store = glyph_store();
    let (gfx, ids) = partial_repaint(&mut store);
    let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
        store,
        yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
    )
    .unwrap();
    renderer.render_frame_streaming(&gfx.frame()).unwrap();
    for (id, expected) in ids.into_iter().zip(partial_expected()) {
        assert_eq!(renderer.read_snapshot(id).unwrap().rgba, expected);
    }
}

#[test]
pub(super) fn repaint_crop_soft_and_save() {
    let mut store = glyph_store();
    let (before, gfx, ids) = repaint_crop(&mut store);
    let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
    let image = capture.capture(&gfx, b"left").unwrap().unwrap();
    assert_eq!(image.rgba, [64, 32, 16, 128].repeat(4));
    let mut renderer = SoftRenderer::new(store);
    renderer.render_frame(&before);
    renderer.render_frame(&gfx.frame());
    for (id, expected) in ids.into_iter().zip(repaint_expected()) {
        assert_eq!(renderer.snapshot_surface(id).unwrap().rgba, expected);
    }
    assert!(gfx.images().is_empty() && gfx.copies().is_empty());
    let table = screen_copy_table();
    let info = |key| {
        gfx.query_info(
            "CGINFO",
            &[
                arg(&table, "CGINFO", "ID", Value::Str(b"left".to_vec())),
                arg(&table, "CGINFO", key, Value::Int(1)),
            ],
        )
        .unwrap()
    };
    assert_eq!(info("MFILE"), Value::Str(b"patch".to_vec()));
    assert_eq!(info("SX"), Value::Int(2));
}

#[test]
pub(super) fn repaint_crop_gpu() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let mut store = glyph_store();
    let (before, gfx, ids) = repaint_crop(&mut store);
    let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
        store,
        yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
    )
    .unwrap();
    renderer.render_frame_streaming(&before).unwrap();
    renderer.render_frame_streaming(&gfx.frame()).unwrap();
    for (id, expected) in ids.into_iter().zip(repaint_expected()) {
        assert_eq!(renderer.read_snapshot(id).unwrap().rgba, expected);
    }
}

#[test]
pub(super) fn resident_crop_chain_soft_and_save() {
    let mut store = glyph_store();
    let (gfx, ids) = resident_crop_chain(&mut store);
    let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
    let mut renderer = SoftRenderer::new(store);
    renderer.render_frame(&gfx.frame());
    for ((id, name), expected) in ids
        .into_iter()
        .zip([b"left".as_slice(), b"right", b"empty"])
        .zip(resident_crop_expected())
    {
        assert_eq!(renderer.snapshot_surface(id).unwrap().rgba, expected);
        assert_eq!(capture.capture(&gfx, name).unwrap().unwrap().rgba, expected);
    }
    assert!(gfx.copies().is_empty());
}

#[test]
pub(super) fn resident_crop_chain_gpu() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let mut store = glyph_store();
    let (gfx, ids) = resident_crop_chain(&mut store);
    let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
        store,
        yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
    )
    .unwrap();
    renderer.set_defer_snapshots(false);
    let frame = gfx.frame();
    renderer.render_frame_streaming(&frame).unwrap();
    for (id, expected) in ids.into_iter().zip(resident_crop_expected()) {
        assert_eq!(renderer.read_snapshot(id).unwrap().rgba, expected);
    }
    renderer.render_frame_streaming(&frame).unwrap();
    assert_eq!(renderer.render_phases().copy_count, 0);
}

#[test]
pub(super) fn hidden_resident_crop_releases_gpu_storage_and_can_reappear() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let mut store = glyph_store();
    let (gfx, ids) = resident_crop_chain(&mut store);
    let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
        store,
        yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
    )
    .unwrap();
    renderer.set_defer_snapshots(true);
    let mut frame = gfx.frame();
    renderer.render_frame_streaming(&frame).unwrap();
    assert!(renderer.has_snapshot(ids[0]));
    let passes = std::mem::take(&mut frame.passes);
    frame.frame += 1;
    renderer.render_frame_streaming(&frame).unwrap();
    assert!(!renderer.has_snapshot(ids[0]), "unused crop retained by GPU");
    frame.frame += 1;
    frame.passes = passes;
    renderer.render_frame_streaming(&frame).unwrap();
    assert_eq!(
        renderer.read_snapshot(ids[0]).unwrap().rgba,
        resident_crop_expected()[0]
    );
}
