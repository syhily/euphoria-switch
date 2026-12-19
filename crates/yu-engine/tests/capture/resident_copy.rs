use yu_engine::capture::GfxCapture;
use yu_format::Codec;
use yu_gfx::CopyId;
use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::LayerCapture;
use yu_gfx::SizeU32;
use yu_gfx::TextureRef;
use yu_gfx::Viewport;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_render::soft::SoftRenderer;
use yu_render::soft::TextureStore;
use yu_vfs::SharedMem;

use crate::arg;
use crate::call;
use crate::glyph_helpers::INK;
use crate::glyph_helpers::OTHER;
use crate::glyph_helpers::PAPER;
use crate::glyph_helpers::glyph_store;
use crate::screen_copy_table;

pub(super) fn replace_before_render(store: &mut TextureStore) -> (GfxState, [CopyId; 2]) {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(2, 1)));
    let layer = |key: &[u8]| yu_gfx::path::normalize(key, None, false).path;
    gfx.set_resident_assets(store.resident_assets());
    gfx.set_layer_asset(&layer(b"src"), b"patch".to_vec(), SizeU32 { width: 2, height: 1 });
    let copy = |dest: &[u8], kind| {
        call(
            1,
            "CGACT",
            vec![
                arg(&table, "CGACT", "ID", Value::Str(b"src".to_vec())),
                arg(&table, "CGACT", "ID2", Value::Str(dest.to_vec())),
                arg(&table, "CGACT", kind, Value::Int(1)),
            ],
        )
    };
    store.insert_rgba(b"patch", 2, 1, INK.repeat(2));
    for ev in [VmEvent::FrameStart { frame: 1 }, copy(b"old", "COPY")] {
        gfx.on_event(&ev);
    }
    assert!(store.insert_rgba(b"patch", 2, 1, PAPER.repeat(2)).is_none());
    for ev in [
        copy(b"new", "COPY2"),
        call(
            1,
            "CGEND",
            vec![arg(&table, "CGEND", "ID", Value::Str(b"src".to_vec()))],
        ),
        VmEvent::FrameEnd { frame: 1 },
    ] {
        gfx.on_event(&ev);
    }
    let ids = [b"old", b"new"].map(|key| {
        let TextureRef::Snapshot(id) = gfx.layer(&layer(key)).unwrap().texture else {
            panic!("snapshot")
        };
        id
    });
    (gfx, ids)
}

pub(super) struct NoLookup;
impl yu_gfx::TextureSampler for NoLookup {
    fn size(&mut self, _: &TextureRef) -> Option<SizeU32> {
        panic!("live size lookup")
    }
    fn sample(&mut self, _: &TextureRef, _: i64, _: i64) -> Option<[u8; 4]> {
        panic!("live pixel lookup")
    }
}

#[test]
pub(super) fn resident_copy_before_render_info() {
    let table = screen_copy_table();
    let (gfx, _) = replace_before_render(&mut glyph_store());
    let query = |name| {
        gfx.query_info_with(
            "CGINFO",
            &[
                arg(&table, "CGINFO", "ID", Value::Str(b"old".to_vec())),
                arg(&table, "CGINFO", name, Value::Int(1)),
            ],
            Some(&mut NoLookup),
        )
        .unwrap()
    };
    assert_eq!(query("COLOR"), Value::Int(0xdcb428));
}

#[test]
pub(super) fn resident_copy_before_render_soft_and_save() {
    let mut store = glyph_store();
    let (gfx, ids) = replace_before_render(&mut store);
    let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
    let mut renderer = SoftRenderer::new(store);
    renderer.render_frame(&gfx.frame());
    for ((id, key), color) in ids.into_iter().zip([b"old", b"new"]).zip([INK, PAPER]) {
        assert_eq!(renderer.snapshot_surface(id).unwrap().rgba, color.repeat(2));
        assert_eq!(capture.capture(&gfx, key).unwrap().unwrap().rgba, color.repeat(2));
    }
    assert!(gfx.copies().is_empty());
}

#[test]
pub(super) fn resident_copy_before_render_gpu() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let mut store = glyph_store();
    let (gfx, ids) = replace_before_render(&mut store);
    let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
        store,
        yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
    )
    .unwrap();
    renderer.render_frame_streaming(&gfx.frame()).unwrap();
    for (id, color) in ids.into_iter().zip([INK, PAPER]) {
        assert_eq!(renderer.read_snapshot(id).unwrap().rgba, color.repeat(2));
    }
}

pub(super) fn resident_crop_chain(store: &mut TextureStore) -> (GfxState, [CopyId; 3]) {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
    gfx.set_resident_assets(store.resident_assets());
    let layer = |key: &[u8]| yu_gfx::path::normalize(key, None, false).path;
    store.insert_rgba(b"patch", 3, 2, [PAPER, INK, OTHER, OTHER, PAPER, INK].concat());
    gfx.set_layer_asset(&layer(b"src"), b"patch".to_vec(), SizeU32 { width: 3, height: 2 });
    let crop = |src: &[u8], dst: &[u8], kind, rect| {
        let mut args = vec![
            arg(&table, "CGACT", "ID", Value::Str(src.to_vec())),
            arg(&table, "CGACT", "ID2", Value::Str(dst.to_vec())),
            arg(&table, "CGACT", kind, Value::Int(1)),
        ];
        for (field, value) in ["X", "Y", "X2", "Y2"].into_iter().zip(rect) {
            args.push(arg(&table, "CGACT", field, Value::Int(value)));
        }
        call(1, "CGACT", args)
    };
    for ev in [
        VmEvent::FrameStart { frame: 1 },
        crop(b"src", b"left", "COPY", [1, -1, 4, 1]),
        crop(b"left", b"right", "COPY2", [1, 1, 2, 3]),
        crop(b"left", b"empty", "COPY2", [2, 0, 3, 1]),
    ] {
        gfx.on_event(&ev);
    }
    store.insert_rgba(b"patch", 3, 2, [255; 4].repeat(6));
    for ev in [
        call(
            1,
            "CGEND",
            vec![arg(&table, "CGEND", "ID", Value::Str(b"src".to_vec()))],
        ),
        VmEvent::FrameEnd { frame: 1 },
    ] {
        gfx.on_event(&ev);
    }
    let ids = [b"left".as_slice(), b"right", b"empty"].map(|key| {
        let TextureRef::Snapshot(id) = gfx.layer(&layer(key)).unwrap().texture else {
            panic!("snapshot")
        };
        id
    });
    (gfx, ids)
}

pub(super) fn resident_crop_expected() -> [Vec<u8>; 3] {
    [[INK, OTHER, PAPER, INK].concat(), INK.to_vec(), [OTHER, INK].concat()]
}

pub(super) fn transformed_crop(store: &mut TextureStore) -> (GfxState, [CopyId; 4]) {
    let (mut gfx, _) = resident_crop_chain(store);
    let table = screen_copy_table();
    let act = |key, value| arg(&table, "CGACT", key, value);
    let change = |kind| {
        call(
            2,
            "CGACT",
            vec![act("ID", Value::Str(b"left".to_vec())), act(kind, Value::Int(1))],
        )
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
    for ev in [
        VmEvent::FrameStart { frame: 2 },
        copy(b"before"),
        change("HORIZONTAL"),
        copy(b"across"),
        change("VERTICAL"),
        copy(b"both"),
        change("REVERSE"),
        VmEvent::FrameEnd { frame: 2 },
    ] {
        gfx.on_event(&ev);
    }
    let ids = [b"before".as_slice(), b"across", b"both", b"left"].map(|key| {
        let layer = gfx.layer(&yu_gfx::path::normalize(key, None, false).path).unwrap();
        let TextureRef::Snapshot(id) = layer.texture else {
            panic!("snapshot")
        };
        id
    });
    (gfx, ids)
}

pub(super) fn transform_expected() -> [Vec<u8>; 4] {
    [
        resident_crop_expected()[0].clone(),
        [OTHER, INK, INK, PAPER].concat(),
        [INK, PAPER, OTHER, INK].concat(),
        [
            [35, 75, 215, 255],
            [243, 219, 201, 255],
            [185, 215, 135, 255],
            [35, 75, 215, 255],
        ]
        .concat(),
    ]
}

#[test]
pub(super) fn transform_crop_save_and_soft() {
    let mut store = glyph_store();
    let (gfx, ids) = transformed_crop(&mut store);
    let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
    for (key, expected) in [b"before".as_slice(), b"across", b"both", b"left"]
        .into_iter()
        .zip(transform_expected())
    {
        assert_eq!(capture.capture(&gfx, key).unwrap().unwrap().rgba, expected, "{key:?}");
    }
    assert!(gfx.images().is_empty() && gfx.copies().is_empty());
    let mut renderer = SoftRenderer::new(store);
    renderer.render_frame(&gfx.frame());
    for (id, expected) in ids.into_iter().zip(transform_expected()) {
        assert_eq!(renderer.snapshot_surface(id).unwrap().rgba, expected);
    }
}

#[test]
pub(super) fn transform_crop_gpu() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let mut store = glyph_store();
    let (gfx, ids) = transformed_crop(&mut store);
    let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
        store,
        yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
    )
    .unwrap();
    renderer.render_frame_streaming(&gfx.frame()).unwrap();
    for (id, expected) in ids.into_iter().zip(transform_expected()) {
        assert_eq!(renderer.read_snapshot(id).unwrap().rgba, expected);
    }
}
