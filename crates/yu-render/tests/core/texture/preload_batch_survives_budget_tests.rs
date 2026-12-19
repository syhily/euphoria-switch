use transparent_pixels_normalise_to_tests::CountingSource;
use yu_gfx::ImageFormat;
use yu_gfx::TextureRef;
use yu_gfx::surface::Texture;
use yu_render::core::texture::*;
use yu_vfs::Codec;
use yu_vfs::MemSource;

use super::transparent_pixels_normalise_to_tests::png_2x1;
use super::transparent_pixels_normalise_to_tests::png_solid;
use super::transparent_pixels_normalise_to_tests::store;
use super::*;

#[test]
fn preload_batch_survives_budget_until_next_frame() {
    let mut store = store(
        &[
            (b"a/img.png", png_solid([1, 2, 3, 255])),
            (b"b/img.png", png_solid([4, 5, 6, 255])),
        ],
        vec![ImageFormat::Png],
    );
    store.set_budget_bytes(8);
    store.preload_parallel(&[b"a/img".to_vec(), b"b/img".to_vec()]);
    assert_eq!(
        store.resident_bytes(),
        16,
        "warmup allows temporary over-budget within the frame"
    );

    store.begin_frame();
    assert!(store.resolved_path(b"a/img").is_some());
    assert!(store.resolved_path(b"b/img").is_some());
    assert_eq!(store.resident_bytes(), 16);

    store.begin_frame();
    assert!(store.resolved_path(b"a/img").is_none());
    assert_eq!(store.resolved_path(b"b/img"), Some(b"b/img.png".as_slice()));
    assert_eq!(store.resident_bytes(), 8);
}

#[test]
fn missing_asset_has_diag_and_issue() {
    let mut store = store(&[], vec![ImageFormat::Png, ImageFormat::Bmp]);
    let err = store.resolve(b"nope").expect_err("must fail");
    assert_eq!(err.code, code::MISSING);
    let issues = store.issues();
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].key, b"nope");
    assert_eq!(issues[0].code, code::MISSING);

    assert!(issues[0].detail.contains("tried 3 candidates"));
}

#[test]
fn resolves_same_name_in_other_encoding() {
    let mut store = store(&[(b"cgsys/x/tip_s_\xa3\xaf.png", png_2x1())], vec![ImageFormat::Png]);
    let tex = store.resolve(b"cgsys/x/tip_s_\x81\x5e").expect("fallback hit");
    assert_eq!(tex.width, 2);
    assert_eq!(
        store.resolved_path(b"cgsys/x/tip_s_\x81\x5e"),
        Some(b"cgsys/x/tip_s_\xa3\xaf.png".as_slice())
    );
    assert_eq!(store.name_fallback_hits(), 1);
}

#[test]
fn missing_asset_reports_same_name_in_other_encoding_when_fallback_off() {
    let mut store = store(&[(b"cgsys/x/tip_s_\xa3\xaf.png", png_2x1())], vec![ImageFormat::Png]);
    store.set_name_fallback(false);
    let err = store
        .resolve(b"cgsys/x/tip_s_\x81\x5e")
        .expect_err("must miss with the fallback off");
    assert_eq!(err.code, code::MISSING);
    let detail = &store.issues()[0].detail;
    assert!(
        detail.contains("different codec") && detail.contains("gbk"),
        "detail must point out the GBK same-name entry: {detail}"
    );
}

#[test]
fn exact_bytes_win_over_encoding_fallback() {
    let mut store = store(
        &[
            (b"cgsys/x/tip_s_\xa3\xaf.png", png_solid([1, 2, 3, 255])),
            (b"cgsys/x/tip_s_\x81\x5e.png", png_solid([4, 5, 6, 255])),
        ],
        vec![ImageFormat::Png],
    );
    let tex = store.resolve(b"cgsys/x/tip_s_\x81\x5e").expect("exact");
    assert_eq!(tex.pixel(0, 0), Some([4, 5, 6, 255]));
    assert_eq!(store.name_fallback_hits(), 0);
}

#[test]
fn decode_failure_is_terminal_for_first_hit() {
    let mut store = store(
        &[(b"broken.png", b"not a png".to_vec()), (b"broken.bmp", png_2x1())],
        vec![ImageFormat::Png, ImageFormat::Bmp],
    );
    let err = store.resolve(b"broken").expect_err("decode must fail");
    assert_eq!(err.code, code::DECODE);
    assert_eq!(store.decoded_count(), 0);
}

#[test]
fn decode_failure_is_not_read_again_on_a_later_frame() {
    let inner = yu_vfs::SharedMem::new(Codec::Cp932);
    inner.insert(b"broken.png", b"not a png".to_vec()).expect("insert");
    let opens = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let source = CountingSource {
        inner,
        opens: std::sync::Arc::clone(&opens),
    };
    let mut store = TextureStore::new(Box::new(source), Codec::Cp932, vec![ImageFormat::Png]);

    assert!(store.resolve(b"broken").is_err());
    store.begin_frame();
    assert!(store.resolve(b"broken").is_err());
    assert_eq!(opens.load(std::sync::atomic::Ordering::Relaxed), 1);
}

#[test]
fn psb_is_reported_as_unsupported() {
    let mut store = store(&[(b"cg/x.psb", vec![0u8; 4])], vec![ImageFormat::Psb]);
    let err = store.resolve(b"cg/x").expect_err("psb unsupported");
    assert_eq!(err.code, code::UNSUPPORTED);
    assert_eq!(store.issues()[0].code, code::UNSUPPORTED);
}

#[test]
fn solid_black_and_other_refs() {
    let mut store = store(&[], vec![ImageFormat::Png]);
    let black = store.resolve_ref(&TextureRef::SolidBlack1x1).expect("solid");
    assert_eq!((black.width, black.height), (1, 1));

    assert_eq!(black.pixel(0, 0), Some(SOLID_BLACK_PX));

    for texture in [
        TextureRef::None,
        TextureRef::Snapshot(yu_gfx::CopyId(1)),
        TextureRef::Offscreen(yu_gfx::LayerId::new(b":/W0/X".to_vec())),
    ] {
        let err = store.resolve_ref(&texture).expect_err("unsupported");
        assert_eq!(err.code, code::UNSUPPORTED);
    }
    assert!(
        store.issues().is_empty(),
        "non-asset refs do not enter the missing list"
    );
}

#[test]
fn resident_assets_track_source_alpha_channel() {
    let mut store = TextureStore::new(Box::new(MemSource::new(Codec::Cp932)), Codec::Cp932, Vec::new());
    let assets = store.resident_assets();
    assert!(!assets.has_alpha_channel(b"movie"));

    store.insert_rgba_with_alpha_channel(b"movie", 1, 1, vec![1, 2, 3, 4]);
    assert!(assets.has_alpha_channel(b"movie"));
    assert_eq!(store.resolve_shared(b"movie").unwrap().rgba, vec![1, 2, 3, 4]);

    store.insert_rgba(b"movie", 1, 1, vec![5, 6, 7, 255]);
    assert!(!assets.has_alpha_channel(b"movie"));
}

#[test]
fn published_pixels_are_adopted_without_a_decode() {
    let mut store = TextureStore::new(Box::new(MemSource::new(Codec::Cp932)), Codec::Cp932, Vec::new());
    assert!(store.resolve_shared(b"late.png").is_err());
    let pixels = std::rc::Rc::new(Texture {
        width: 2,
        height: 1,
        rgba: vec![9, 8, 7, 255, 6, 5, 4, 255],
    });
    store
        .resident_assets()
        .publish(std::rc::Rc::from(b"late.png".as_slice()), &pixels);
    let adopted = store.load_shared(b"late.png").expect("adopted");
    assert!(std::rc::Rc::ptr_eq(&adopted, &pixels));
    assert_eq!(store.decoded_count(), 0);
    let again = store.load_shared(b"late.png").expect("cached");
    assert!(std::rc::Rc::ptr_eq(&again, &pixels));
    assert!(store.load_shared(b"absent.png").is_none());
}

#[test]
fn insert_rgba_returns_replaced_buffer() {
    let mut store = TextureStore::new(Box::new(MemSource::new(Codec::Cp932)), Codec::Cp932, Vec::new());

    assert!(store.insert_rgba(b"movie", 1, 1, vec![1, 2, 3, 4]).is_none());
    let spare = store.insert_rgba(b"movie", 1, 1, vec![5, 6, 7, 8]);
    assert_eq!(spare.as_deref(), Some(&[1u8, 2, 3, 4][..]));
    let texture = store.resolve_shared(b"movie").expect("texture");
    assert_eq!(texture.rgba, vec![5, 6, 7, 8]);
}
