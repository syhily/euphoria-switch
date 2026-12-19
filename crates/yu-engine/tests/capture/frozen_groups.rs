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
use yu_render::soft::SoftRenderer;
use yu_vfs::SharedMem;

use crate::arg;
use crate::call;
use crate::glyph_helpers::OTHER;
use crate::glyph_helpers::PAPER;
use crate::glyph_helpers::glyph_store;
use crate::screen_copy_table;

#[test]
pub(super) fn rectpaint_coordinates_clamp_to_last_source_pixel() {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(2, 2)));
    for ev in [
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"page".to_vec())),
                arg(&table, "CG", "Z", Value::Int(0)),
                arg(&table, "CG", "FILE", Value::Str(Vec::new())),
                arg(&table, "CG", "SX", Value::Int(2)),
                arg(&table, "CG", "SY", Value::Int(2)),
            ],
        ),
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
                arg(&table, "CGACT", "X", Value::Int(-5)),
                arg(&table, "CGACT", "Y", Value::Int(99)),
                arg(&table, "CGACT", "X2", Value::Int(-7)),
                arg(&table, "CGACT", "Y2", Value::Int(88)),
                arg(&table, "CGACT", "SET", Value::Int(0xff462878)),
            ],
        ),
    ] {
        gfx.on_event(&ev);
    }
    let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
    assert_eq!(
        capture.capture(&gfx, b"page").unwrap().unwrap().rgba,
        [PAPER, PAPER, OTHER, PAPER].concat()
    );
}

pub(super) fn frozen_group_versions(kind: &str, visible: bool) -> (CompositorFrame, [(CopyId, Vec<u8>); 3]) {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(5, 4)));
    let cg = |key, value| arg(&table, "CG", key, value);
    let act = |key, value| arg(&table, "CGACT", key, value);
    let layer = |id: &[u8], x, y, z, enabled: bool| {
        let group = id.ends_with(b"/");
        let mut args = vec![
            cg("ID", Value::Str(id.to_vec())),
            cg("E", Value::Int(i64::from(enabled))),
            cg("X", Value::Int(x)),
            cg("Y", Value::Int(y)),
            cg("Z", Value::Int(z)),
            cg("SX", Value::Int(if group { 3 } else { 2 })),
            cg("SY", Value::Int(2)),
        ];
        if !group {
            args.push(cg("FILE", Value::Str(vec![])));
        }
        call(1, "CG", args)
    };
    let paint = |id: &[u8], color| {
        call(
            1,
            "CGACT",
            vec![
                act("ID", Value::Str(id.to_vec())),
                act("RECTPAINT3", Value::Int(1)),
                act("SET", Value::Int(color)),
            ],
        )
    };
    let copy = |dst: &[u8]| {
        call(
            1,
            "CGACT",
            vec![
                act("ID", Value::Str(b"panel/".to_vec())),
                act("ID2", Value::Str(dst.to_vec())),
                act(kind, Value::Int(1)),
            ],
        )
    };
    let remove = |id: &[u8]| call(1, "CGEND", vec![arg(&table, "CGEND", "ID", Value::Str(id.to_vec()))]);
    let red = [255, 0, 0, 255];
    let blue = [0, 0, 255, 255];
    let green = [0, 255, 0, 255];
    let clear = [0; 4];
    let first = [red, blue, blue, red, red, clear].concat();
    let second = [green, green, clear, green, green, clear].concat();
    for ev in [
        VmEvent::FrameStart { frame: 1 },
        layer(b"panel/", 1, 1, 0, visible),
        layer(b"panel/top", 1, -1, 2, true),
        paint(b"panel/top", 0xff0000ff),
        layer(b"panel/base", 0, 0, 1, true),
        paint(b"panel/base", 0xffff0000),
        layer(b"panel/hidden", 0, 0, 3, false),
        paint(b"panel/hidden", 0xffffffff),
        copy(b"first"),
        call(
            1,
            "CGACT",
            vec![
                act("ID", Value::Str(b"panel/".to_vec())),
                act("ID2", Value::Str(b"crop".to_vec())),
                act(kind, Value::Int(1)),
                act("X", Value::Int(1)),
                act("X2", Value::Int(2)),
            ],
        ),
        paint(b"panel/base", 0xff00ff00),
        remove(b"panel/top"),
        copy(b"second"),
        remove(b"panel/"),
        layer(b"panel/", 0, 0, 0, true),
        layer(b"panel/base", 0, 0, 1, true),
        paint(b"panel/base", 0xffffffff),
    ] {
        gfx.on_event(&ev);
    }
    let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
    let mut check = |name: &[u8], expected: Vec<u8>| {
        let layer = gfx.layer(&yu_gfx::path::normalize(name, None, false).path).unwrap();
        let TextureRef::Snapshot(id) = layer.texture else {
            panic!("missing group snapshot")
        };
        assert_eq!(layer.transform.x, if kind == "COPY" { 1.0 } else { 0.0 });
        let image = capture
            .capture(&gfx, name)
            .unwrap()
            .expect("group pixels before render");
        assert_eq!((image.width, image.height), (if name == b"crop" { 2 } else { 3 }, 2));
        assert_eq!(image.rgba, expected);
        (id, expected)
    };
    let versions = [
        check(b"first", first),
        check(b"second", second),
        check(b"crop", [blue, blue, red, clear].concat()),
    ];
    assert!(gfx.copies().is_empty() && gfx.images().is_empty());
    for ev in [
        VmEvent::FrameEnd { frame: 1 },
        VmEvent::FrameStart { frame: 2 },
        VmEvent::FrameEnd { frame: 2 },
    ] {
        gfx.on_event(&ev);
    }
    (gfx.frame(), versions)
}

#[test]
pub(super) fn filled_group_copy_soft_and_save() {
    for kind in ["COPY", "COPY2"] {
        for visible in [true, false] {
            let (frame, versions) = frozen_group_versions(kind, visible);
            let mut renderer = SoftRenderer::new(glyph_store());
            renderer.render_frame(&frame);
            for (id, expected) in versions {
                assert_eq!(renderer.snapshot_surface(id).unwrap().rgba, expected);
            }
        }
    }
}

#[test]
pub(super) fn filled_group_copy_gpu() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    for kind in ["COPY", "COPY2"] {
        for visible in [true, false] {
            let (frame, versions) = frozen_group_versions(kind, visible);
            let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
                glyph_store(),
                yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
            )
            .unwrap();
            renderer.set_defer_snapshots(false);
            renderer.render_frame_streaming(&frame).unwrap();
            for (id, expected) in versions {
                assert_eq!(renderer.read_snapshot(id).unwrap().rgba, expected);
            }
        }
    }
}
