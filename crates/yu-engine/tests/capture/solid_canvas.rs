use yu_engine::capture::GfxCapture;
use yu_format::Codec;
use yu_gfx::CopyId;
use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::LayerCapture;
use yu_gfx::TextureRef;
use yu_gfx::Viewport;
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
use crate::screen_crop::patch_store;

pub(super) fn painted_canvas() -> (GfxState, [CopyId; 3]) {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
    let act = |key, value| arg(&table, "CGACT", key, value);
    let paint = |kind, color| {
        call(
            1,
            "CGACT",
            vec![
                act("ID", Value::Str(b"canvas".to_vec())),
                act(kind, Value::Int(1)),
                act("SET", Value::Int(color)),
            ],
        )
    };
    let copy = |source: &[u8], dest: &[u8], kind, x| {
        call(
            1,
            "CGACT",
            vec![
                act("ID", Value::Str(source.to_vec())),
                act("ID2", Value::Str(dest.to_vec())),
                act(kind, Value::Int(1)),
                act("X", Value::Int(x)),
            ],
        )
    };
    for ev in [
        VmEvent::FrameStart { frame: 1 },
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"canvas".to_vec())),
                arg(&table, "CG", "Z", Value::Int(0)),
                arg(&table, "CG", "FILE", Value::Str(Vec::new())),
                arg(&table, "CG", "SX", Value::Int(3)),
                arg(&table, "CG", "SY", Value::Int(2)),
            ],
        ),
        paint("RECTPAINT", 0xaa1020),
        paint("RECTPAINT2", 128),
        copy(b"canvas", b"all", "COPY", 0),
        copy(b"all", b"part", "COPY2", 1),
        copy(b"part", b"last", "COPY2", 1),
        paint("RECTPAINT3", 0xff0080ff),
        VmEvent::FrameEnd { frame: 1 },
    ] {
        gfx.on_event(&ev);
    }
    assert!(
        gfx.images().is_empty() && gfx.copies().is_empty(),
        "solid canvas replay"
    );
    let ids = [b"all".as_slice(), b"part", b"last"].map(|key| {
        let layer = gfx.layer(&yu_gfx::path::normalize(key, None, false).path).unwrap();
        let TextureRef::Snapshot(id) = layer.texture else {
            panic!("missing snapshot")
        };
        id
    });
    (gfx, ids)
}

pub(super) fn canvas_expected() -> [Vec<u8>; 3] {
    let px = [170, 16, 32, 128];
    [px.repeat(6), px.repeat(4), px.repeat(2)]
}

#[test]
pub(super) fn solid_canvas_capture_and_soft_pixels() {
    let (gfx, ids) = painted_canvas();
    let mut capture = GfxCapture::new(patch_store(&Surface::new(1, 1, [0; 4])), SharedMem::new(Codec::Cp932));
    let source = capture.capture(&gfx, b"canvas").unwrap().unwrap();
    assert_eq!(source.rgba, [0, 128, 255, 255].repeat(6));
    let mut renderer = SoftRenderer::new(TextureStore::new(
        Box::new(MemSource::new(Codec::Cp932)),
        Codec::Cp932,
        vec![],
    ));
    renderer.render_frame(&gfx.frame());
    for (((name, id), size), expected) in [b"all".as_slice(), b"part", b"last"]
        .into_iter()
        .zip(ids)
        .zip([(3, 2), (2, 2), (1, 2)])
        .zip(canvas_expected())
    {
        let image = capture.capture(&gfx, name).unwrap().unwrap();
        assert_eq!((image.width, image.height), size);
        assert_eq!(image.rgba, expected);
        assert_eq!(renderer.snapshot_surface(id).unwrap().rgba, expected);
    }
}

#[test]
pub(super) fn solid_canvas_gpu_pixels() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let (gfx, ids) = painted_canvas();
    let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
        TextureStore::new(Box::new(MemSource::new(Codec::Cp932)), Codec::Cp932, vec![]),
        yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
    )
    .unwrap();
    let frame = gfx.frame();
    for _ in 0..2 {
        renderer.render_frame_streaming(&frame).unwrap();
        for (id, expected) in ids.into_iter().zip(canvas_expected()) {
            assert_eq!(renderer.read_snapshot(id).unwrap().rgba, expected);
        }
    }
    assert_eq!(renderer.surface_stats().created, 0);
}

pub(super) fn same_frame_copies(recreate: bool) -> (GfxState, [CopyId; 2]) {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(4, 2)));
    let source = |cmd| arg(&table, cmd, "ID", Value::Str(b"source".to_vec()));
    let create = || {
        call(
            1,
            "CG",
            vec![
                source("CG"),
                arg(&table, "CG", "Z", Value::Int(0)),
                arg(&table, "CG", "FILE", Value::Str(Vec::new())),
            ],
        )
    };
    let paint = |color| {
        call(
            1,
            "CGACT",
            vec![
                source("CGACT"),
                arg(&table, "CGACT", "RECTPAINT3", Value::Int(1)),
                arg(&table, "CGACT", "SET", Value::Int(color)),
            ],
        )
    };
    let copy = |kind, dest: &[u8]| {
        call(
            1,
            "CGACT",
            vec![
                source("CGACT"),
                arg(&table, "CGACT", "ID2", Value::Str(dest.to_vec())),
                arg(&table, "CGACT", kind, Value::Int(1)),
            ],
        )
    };
    for ev in [
        VmEvent::FrameStart { frame: 1 },
        create(),
        paint(0xffff0000),
        copy("COPY", b"red"),
        paint(0xff0000ff),
        copy("COPY2", b"blue"),
    ] {
        gfx.on_event(&ev);
    }
    if recreate {
        for ev in [call(1, "CGEND", vec![source("CGEND")]), create(), paint(0xff00ff00)] {
            gfx.on_event(&ev);
        }
    }
    gfx.on_event(&(VmEvent::FrameEnd { frame: 1 }));
    let ids = [b"red".as_slice(), b"blue"].map(|id| {
        let layer = gfx.layer(&yu_gfx::path::normalize(id, None, false).path).unwrap();
        let TextureRef::Snapshot(id) = layer.texture else {
            panic!("expected COPY snapshot")
        };
        id
    });
    (gfx, ids)
}
