use rustc_hash::FxHashSet;
use yu_format::Codec;
use yu_gfx::ImageFormat;
use yu_render::core::texture::TextureStore;
use yu_render::core::texture::has_extension;
use yu_render::core::texture::known_extension_format;
use yu_render::core::texture::last_component;

use crate::texture::fixtures::png_2x1;
use crate::texture::fixtures::png_solid;
use crate::texture::fixtures::store;
use crate::texture::fixtures::wait_prefetch_idle;

#[test]
fn prefetch_miss_falls_back_to_sync_load() {
    let mut store = store(&[], vec![ImageFormat::Png]);
    store.set_prefetch_enabled(true);

    assert_eq!(store.prefetch_request(&[b"img/missing".to_vec()]), 0);
    assert!(store.resolve(b"img/missing").is_err());
    assert_eq!(
        store.prefetch_stats().errors,
        0,
        "pack read failures must not count as decode failures"
    );
}

#[test]
fn missing_failure_recovers_synchronously_on_a_later_frame() {
    let source = yu_vfs::SharedMem::new(Codec::Cp932);
    let mut store = TextureStore::new(Box::new(source.clone()), Codec::Cp932, vec![ImageFormat::Png]);

    assert!(store.resolve(b"img/late").is_err());
    source.insert(b"img/late.png", png_2x1()).expect("insert");
    assert!(store.resolve(b"img/late").is_err());
    store.begin_frame();
    let texture = store.resolve(b"img/late").expect("recovered asset");
    assert_eq!(texture.pixel(1, 0), Some([0, 255, 0, 128]));
    assert_eq!(store.decoded_count(), 1);
}

#[test]
fn missing_failure_recovers_through_prefetch_on_a_later_frame() {
    let source = yu_vfs::SharedMem::new(Codec::Cp932);
    let mut store = TextureStore::new(Box::new(source.clone()), Codec::Cp932, vec![ImageFormat::Png]);
    store.set_prefetch_enabled(true);

    assert!(store.resolve(b"img/late").is_err());
    assert!(store.resolve(b"img/late").is_err());
    source.insert(b"img/late.png", png_2x1()).expect("insert");
    assert!(
        store.resolve(b"img/late").is_err(),
        "a failed key is retried at most once per frame"
    );

    store.begin_frame();
    assert_eq!(store.prefetch_request(&[b"img/late".to_vec()]), 1);
    assert_eq!(store.prefetch_request(&[b"img/late".to_vec()]), 0);
    wait_prefetch_idle(&mut store);
    assert!(store.try_promote_for_upload(b"img/late"));
    let texture = store.resolve(b"img/late").expect("recovered asset");
    assert_eq!(texture.pixel(0, 0), Some([255, 0, 0, 255]));
    assert_eq!(store.prefetch_stats().hits, 1);
    assert_eq!(store.decoded_count(), 1);
}

#[test]
fn prefetch_budget_drops_results_but_sync_path_still_works() {
    let mut store = store(
        &[
            (b"img/a.png", png_solid([1, 2, 3, 255])),
            (b"img/b.png", png_solid([4, 5, 6, 255])),
        ],
        vec![ImageFormat::Png],
    );
    store.set_prefetch_enabled(true);
    store.set_prefetch_budget_bytes(1);
    assert_eq!(store.prefetch_request(&[b"img/a".to_vec(), b"img/b".to_vec()]), 2);
    wait_prefetch_idle(&mut store);
    assert_eq!(
        store.prefetch_stats().bytes,
        0,
        "over-budget results must not stay in the pool"
    );
    assert!(store.prefetch_stats().dropped >= 1, "over-budget must count as dropped");
    assert_eq!(store.cache_len(), 0);

    let tex = store.resolve(b"img/a").expect("sync fallback");
    assert_eq!(tex.pixel(0, 0), Some([1, 2, 3, 255]));
    assert_eq!(store.prefetch_stats().hits, 0, "this one is not a prefetch hit");
}

#[test]
fn probes_in_frame_order_and_decodes_rgba8() {
    let mut store = store(
        &[(b"img/foo.png", png_2x1())],
        vec![ImageFormat::Bmp, ImageFormat::Png, ImageFormat::Jpg],
    );
    let tex = store.resolve(b"img/foo").expect("resolve");
    assert_eq!((tex.width, tex.height), (2, 1));
    assert_eq!(tex.pixel(0, 0), Some([255, 0, 0, 255]));
    assert_eq!(tex.pixel(1, 0), Some([0, 255, 0, 128]));
    assert_eq!(store.resolved_path(b"img/foo"), Some(b"img/foo.png".as_slice()));

    let _ = store.resolve(b"img/foo").expect("cached resolve");
    assert_eq!(store.decoded_count(), 1);
    assert_eq!(store.cache_len(), 1);
}

#[test]
fn existing_raw_key_is_tried_first() {
    let mut store = store(&[(b"img/bar.png", png_2x1())], vec![ImageFormat::Png]);
    let tex = store.resolve(b"img/bar.png").expect("raw key");
    assert_eq!(tex.width, 2);
}

#[test]
fn cp932_trail_backslash_is_not_a_path_separator() {
    let key = b"cg/\x83\x5c.png";
    assert!(has_extension(key, Codec::Cp932));
    assert_eq!(last_component(key, Codec::Cp932), b"\x83\x5c.png");
    assert_eq!(known_extension_format(key), Some(ImageFormat::Png));
    assert!(!has_extension(b"cg/\x83\x5c", Codec::Cp932));
    assert_eq!(last_component(b"cg/\x83\x5c", Codec::Cp932), b"\x83\x5c");
}

#[test]
fn cp932_name_with_extension_resolves_exact_key() {
    let mut store = store(&[(b"cg/\x83\x5c.png", png_2x1())], vec![ImageFormat::Png]);
    let tex = store.resolve(b"cg/\x83\x5c.png").expect("cp932 name");
    assert_eq!(tex.width, 2);
    assert_eq!(
        store.resolved_path(b"cg/\x83\x5c.png"),
        Some(b"cg/\x83\x5c.png".as_slice())
    );
}

#[test]
fn last_component_never_splits_trail_backslash() {
    for lead in (0x81u8..=0x9f).chain(0xe0..=0xfc) {
        let mut key = b"cg/".to_vec();
        key.push(lead);
        key.push(0x5c);
        assert_eq!(
            last_component(&key, Codec::Cp932),
            &[lead, 0x5c],
            "lead={lead:#04x} is split"
        );
        assert!(!has_extension(&key, Codec::Cp932));
        key.extend_from_slice(b".png");
        assert!(has_extension(&key, Codec::Cp932), "lead={lead:#04x}");
    }
}

#[test]
fn parallel_preload_matches_sequential_and_caches() {
    let files = [
        (b"a/img.png".as_slice(), png_solid([1, 2, 3, 255])),
        (b"b/img.png".as_slice(), png_solid([4, 5, 6, 255])),
        (b"c/img.png".as_slice(), png_solid([7, 8, 9, 255])),
    ];
    let keys = vec![
        b"a/img".to_vec(),
        b"a/img".to_vec(),
        b"b/img".to_vec(),
        b"c/img".to_vec(),
        b"missing".to_vec(),
    ];
    let unique = [b"a/img".as_slice(), b"b/img", b"c/img"];

    let mut sequential = store(&files, vec![ImageFormat::Png]);
    for key in unique {
        sequential.resolve(key).expect("sequential");
    }
    let missing = sequential.resolve(b"missing").expect_err("missing").code.to_string();

    let mut parallel = store(&files, vec![ImageFormat::Png]);
    parallel.preload_parallel(&keys);
    assert_eq!(parallel.decoded_count(), 3);

    for key in unique {
        let want = sequential.resolve(key).expect("sequential");
        let got = parallel.resolve(key).expect("preloaded");
        assert_eq!(
            (got.width, got.height, got.rgba.as_slice()),
            (want.width, want.height, want.rgba.as_slice()),
            "parallel results must be byte-identical to serial: {}",
            String::from_utf8_lossy(key)
        );
        assert_eq!(parallel.resolved_path(key), sequential.resolved_path(key));
    }
    assert_eq!(parallel.resolve(b"missing").expect_err("missing").code, missing);

    parallel.preload_parallel(&keys);
    assert_eq!(parallel.decoded_count(), 3);
}

#[test]
fn cache_budget_evicts_only_unreferenced() {
    let mut store = store(
        &[
            (b"a/img.png", png_solid([1, 2, 3, 255])),
            (b"b/img.png", png_solid([4, 5, 6, 255])),
        ],
        vec![ImageFormat::Png],
    );

    store.set_budget_bytes(8);
    let held = store.resolve_shared(b"a/img").expect("a");
    store.resolve(b"b/img").expect("b");
    assert_eq!(
        store.resident_bytes(),
        16,
        "no eviction during insertion (temporary over-budget within the frame is allowed)"
    );
    assert_eq!(
        store.resolved_path(b"a/img"),
        Some(b"a/img.png".as_slice()),
        "textures still held by layers/snapshots must not be evicted"
    );

    drop(held);
    store.set_budget_bytes(8);
    assert!(
        store.resolved_path(b"a/img").is_none(),
        "should be evicted by budget once externally unreferenced"
    );
    assert_eq!(store.resolved_path(b"b/img"), Some(b"b/img.png".as_slice()));
    assert_eq!(store.evicted_count(), 1);
    assert_eq!(store.resident_bytes(), 8);

    assert_eq!(store.take_evicted_keys(), vec![b"a/img".to_vec()]);
    assert!(
        store.take_evicted_keys().is_empty(),
        "must be cleared after one take, or the backend frees the same key every frame"
    );
}

#[test]
fn live_assets_survive_budget_eviction() {
    let mut store = store(
        &[
            (b"a/img.png", png_solid([1, 2, 3, 255])),
            (b"b/img.png", png_solid([4, 5, 6, 255])),
        ],
        vec![ImageFormat::Png],
    );
    store.set_budget_bytes(8);
    store.resolve(b"a/img").expect("a");
    store.resolve(b"b/img").expect("b");

    store.begin_frame();

    let live: FxHashSet<&[u8]> = std::iter::once(b"a/img".as_slice()).collect();
    store.begin_frame_with_live(&live);
    assert_eq!(
        store.resolved_path(b"a/img"),
        Some(b"a/img.png".as_slice()),
        "assets still live this frame must not be evicted by budget"
    );
    assert!(
        store.resolved_path(b"b/img").is_none(),
        "non-live assets are evicted LRU"
    );
    assert_eq!(store.evicted_count(), 1);
    assert_eq!(store.take_evicted_keys(), vec![b"b/img".to_vec()]);
}
