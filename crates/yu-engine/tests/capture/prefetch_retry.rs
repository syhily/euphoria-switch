use yu_format::Codec;
use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::SizeU32;
use yu_gfx::Viewport;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_render::soft::Surface;
use yu_render::soft::TextureStore;
use yu_render::soft::png;
use yu_vfs::SharedMem;

use crate::arg;
use crate::call;
use crate::screen_copy_table;

#[test]
pub(super) fn normal_runtime_prefetch_retries_deferred_image_op_without_preload() {
    let source = SharedMem::new(Codec::Cp932);
    let tuning = yu_render::core::RenderTuning {
        prefetch: true,
        ..yu_render::core::RenderTuning::default()
    };
    let mut store = TextureStore::new_with_tuning(
        Box::new(source.clone()),
        Codec::Cp932,
        vec![yu_gfx::ImageFormat::Png],
        tuning,
    );
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(4, 4)));
    gfx.set_resident_assets(store.resident_assets());
    let cg = |key, value| arg(&table, "CG", key, value);
    let act = |key, value| arg(&table, "CGACT", key, value);
    for ev in [
        VmEvent::FrameStart { frame: 1 },
        call(
            1,
            "CG",
            vec![
                cg("ID", Value::Str(b"late".to_vec())),
                cg("Z", Value::Int(0)),
                cg("FILE", Value::Str(b"late.png".to_vec())),
            ],
        ),
        call(
            1,
            "CG",
            vec![
                cg("ID", Value::Str(b"scaled".to_vec())),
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
                act("ID", Value::Str(b"late".to_vec())),
                act("ID2", Value::Str(b"scaled".to_vec())),
                act("SIZE", Value::Int(1)),
                act("SX", Value::Int(2)),
                act("SY", Value::Int(2)),
            ],
        ),
    ] {
        gfx.on_event(&ev);
    }
    assert_eq!(gfx.images().len(), 1);
    source
        .insert(
            b"late.png",
            png::png_bytes(&Surface::new(2, 2, [0, 255, 0, 255])).unwrap(),
        )
        .unwrap();
    store.begin_frame();
    assert_eq!(store.prefetch_request(&[b"late.png".to_vec()]), 1);
    loop {
        store.begin_frame();
        if store.prefetch_stats().pending == 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    store.resolve(b"late.png").expect("promoted asset");
    gfx.set_asset_size(b"late.png", SizeU32 { width: 2, height: 2 });
    for ev in [VmEvent::FrameStart { frame: 2 }, VmEvent::FrameEnd { frame: 2 }] {
        gfx.on_event(&ev);
    }
    assert!(gfx.images().is_empty(), "deferred op ran after asset arrived");
    let scaled = gfx
        .layer_surface(&yu_gfx::path::normalize(b"scaled", None, false).path)
        .expect("scaled surface");
    assert_eq!(scaled.size(), SizeU32 { width: 2, height: 2 });
    assert_eq!(scaled.pixel(0, 0), Some([0, 255, 0, 255]));
}

#[test]
pub(super) fn normal_runtime_prefetch_missing_asset_recovery_without_preload() {
    let source = SharedMem::new(Codec::Cp932);
    let tuning = yu_render::core::RenderTuning {
        prefetch: true,
        ..yu_render::core::RenderTuning::default()
    };
    let mut store = TextureStore::new_with_tuning(
        Box::new(source.clone()),
        Codec::Cp932,
        vec![yu_gfx::ImageFormat::Png],
        tuning,
    );
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(4, 4)));
    gfx.set_resident_assets(store.resident_assets());
    let cg = |key, value| arg(&table, "CG", key, value);
    for ev in [
        VmEvent::FrameStart { frame: 1 },
        call(
            1,
            "CG",
            vec![
                cg("ID", Value::Str(b"late".to_vec())),
                cg("Z", Value::Int(0)),
                cg("FILE", Value::Str(b"late.png".to_vec())),
            ],
        ),
    ] {
        gfx.on_event(&ev);
    }
    let id = yu_gfx::path::normalize(b"late", None, false).path;
    assert!(store.resolve(b"late.png").is_err());
    let fallback = gfx.layer_surface(&id).expect("missing asset fallback");
    assert_eq!(fallback.size(), SizeU32 { width: 1, height: 1 });
    assert_eq!(fallback.pixel(0, 0), Some([128, 128, 128, 0]));
    source
        .insert(
            b"late.png",
            png::png_bytes(&Surface::new(2, 2, [255, 0, 0, 255])).unwrap(),
        )
        .unwrap();
    store.begin_frame();
    assert_eq!(store.prefetch_request(&[b"late.png".to_vec()]), 1);
    loop {
        store.begin_frame();
        if store.prefetch_stats().pending == 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    store.resolve(b"late.png").expect("promoted asset");
    gfx.set_asset_size(b"late.png", SizeU32 { width: 2, height: 2 });
    let recovered = gfx.layer_surface(&id).expect("recovered asset");
    assert_eq!(recovered.size(), SizeU32 { width: 2, height: 2 });
    assert_eq!(recovered.pixel(0, 0), Some([255, 0, 0, 255]));
}
