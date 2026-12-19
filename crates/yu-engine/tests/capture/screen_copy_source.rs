use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use yu_engine::capture::GfxCapture;
use yu_engine::capture::MirrorPixels;
use yu_engine::capture::crop_mirror_region;
use yu_format::Codec;
use yu_gfx::CopyId;
use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::LayerCapture;
use yu_gfx::Viewport;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_render::soft::Surface;
use yu_render::soft::TextureStore;
use yu_vfs::MemSource;
use yu_vfs::SharedMem;

use crate::FakeSource;
use crate::ScreenSource;
use crate::arg;
use crate::call;
use crate::screen_copy_table;
use crate::screen_crop::cropped_screen;

pub(super) fn screen_copy_state() -> GfxState {
    let table = screen_copy_table();
    let mut config = GfxConfig::new(Viewport::new(800, 600));
    config.image_probe_order = vec![yu_gfx::ImageFormat::Png];
    let mut gfx = GfxState::new(table.clone(), config);
    for ev in [
        VmEvent::FrameStart { frame: 1 },
        call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"THUMB".to_vec())),
                arg(&table, "CG", "Z", Value::Int(0)),
                arg(&table, "CG", "FILE", Value::Str(b"placeholder".to_vec())),
            ],
        ),
        call(
            1,
            "CGACT",
            vec![
                arg(&table, "CGACT", "ID", Value::Str(b":/W0/".to_vec())),
                arg(&table, "CGACT", "ID2", Value::Str(b"THUMB".to_vec())),
                arg(&table, "CGACT", "COPY2", Value::Int(1)),
            ],
        ),
        VmEvent::FrameEnd { frame: 1 },
    ] {
        gfx.on_event(&ev);
    }
    gfx
}

#[test]
pub(super) fn screen_copy_prefers_backend_screen_surface() {
    let store = TextureStore::new(Box::new(MemSource::new(Codec::Cp932)), Codec::Cp932, Vec::new());
    let mut capture = GfxCapture::new(store, SharedMem::new(Codec::Cp932));
    capture.set_last_screen(Some(Arc::new(Surface::new(4, 4, [9, 8, 7, 255]))));
    let calls = Rc::new(RefCell::new(0));
    capture.set_source(Box::new(ScreenSource {
        surface: Some(Surface::new(4, 4, [200, 100, 50, 255])),
        calls: Rc::clone(&calls),
    }));
    capture.set_eager(false);

    let gfx = screen_copy_state();
    assert_eq!(gfx.screen_snapshot_requests(), 1);
    let image = capture
        .capture(&gfx, b"THUMB")
        .expect("capture")
        .expect("screen source must produce a snapshot");
    assert_eq!((image.width, image.height), (4, 4));
    assert_eq!(&image.rgba[..4], [200, 100, 50, 255]);
    assert_eq!(*calls.borrow(), 1);
}

#[test]
pub(super) fn screen_copy_without_frozen_readback_defers_instead_of_replaying() {
    let mut store = TextureStore::new(Box::new(MemSource::new(Codec::Cp932)), Codec::Cp932, Vec::new());
    store.insert_rgba(b"placeholder", 1, 1, vec![200, 100, 50, 255]);
    let mut capture = GfxCapture::new(store, SharedMem::new(Codec::Cp932));
    capture.set_eager(false);
    let gfx = screen_copy_state();
    let id = gfx.copies()[0].id;

    assert!(capture.capture(&gfx, b"THUMB").expect("capture").is_none());
    assert_eq!(capture.missing_pixels, 1);
    assert!(capture.observe(&gfx.frame()).contains(&id));
}

#[test]
pub(super) fn screen_copy_shares_last_surface_without_an_intermediate_copy() {
    let store = TextureStore::new(Box::new(MemSource::new(Codec::Cp932)), Codec::Cp932, Vec::new());
    let mut capture = GfxCapture::new(store, SharedMem::new(Codec::Cp932));
    let screen = Arc::new(Surface::new(4, 4, [9, 8, 7, 255]));
    capture.set_last_screen(Some(Arc::clone(&screen)));
    let gfx = screen_copy_state();
    let id = gfx.copies()[0].id;

    let mirror = capture.chain_snapshot(id, &gfx).expect("screen surface");
    let MirrorPixels::Surface(actual) = mirror else {
        panic!("screen mirror must retain its Surface allocation");
    };
    assert!(Arc::ptr_eq(&screen, &actual));
}

#[test]
pub(super) fn full_crop_preserves_identity_and_partial_crop_copies_exact_region() {
    let mirror = MirrorPixels::Surface(Arc::new(Surface::new(3, 2, [1, 2, 3, 255])));
    let original = mirror.clone();
    let gfx = screen_copy_state();
    let full = crop_mirror_region(mirror, &gfx.copies()[0]).expect("full crop");
    assert!(full.ptr_eq(&original));
    assert!(full.ptr_eq(&full.clone()));

    let (cropped, _) = cropped_screen([1, 1, 2, 2]);
    let partial = crop_mirror_region(original, &cropped.copies()[0]).expect("partial crop");
    assert_eq!((partial.width(), partial.height()), (2, 1));
    assert_eq!(partial.rgba(), Surface::new(2, 1, [1, 2, 3, 255]).rgba);
}

#[test]
pub(super) fn snapshot_source_reads_on_demand_and_caches() {
    let store = TextureStore::new(Box::new(MemSource::new(Codec::Cp932)), Codec::Cp932, Vec::new());
    let mut capture = GfxCapture::new(store, SharedMem::new(Codec::Cp932));
    let calls = Rc::new(RefCell::new(0));
    capture.set_source(Box::new(FakeSource {
        calls: Rc::clone(&calls),
    }));
    capture.set_eager(false);

    let first = capture.snapshot_pixels(CopyId(7)).expect("source read");
    assert_eq!((first.width(), first.height()), (2, 2));
    assert_eq!(first.rgba(), Surface::new(2, 2, [1, 2, 3, 255]).rgba);
    assert_eq!(*calls.borrow(), 1, "first read is on demand");

    let second = capture.snapshot_pixels(CopyId(7)).expect("cached");
    assert!(first.ptr_eq(&second));
    assert_eq!(*calls.borrow(), 1, "the second read must hit the cache");

    assert!(capture.snapshot_pixels(CopyId(8)).is_none());
    assert_eq!(*calls.borrow(), 2, "an unknown snapshot queries the port only once");
}
