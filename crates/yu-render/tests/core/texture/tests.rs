use image::{Rgba, RgbaImage};
use rustc_hash::FxHashSet;
use yu_diag::Diag;
use yu_gfx::surface::Texture;
use yu_gfx::{ImageFormat, TextureRef};
use yu_render::core::texture::*;
use yu_test_support::evidence::{get, ints, rows};
use yu_test_support::repo_str;
use yu_vfs::{Codec, DataSource, LookupKey, MemSource};

#[test]
fn transparent_pixels_normalise_to_grey_128_like_the_engine() {
    let check = |flat: &str| {
        let evidence = rows(flat);
        let inputs = get(&evidence, "transparent_normalisation.input");
        let outputs = get(&evidence, "transparent_normalisation.output");
        let n = inputs.matches('[').count() - 1;
        let pixels = |text: &str| -> Vec<[u8; 4]> {
            let mut it = ints(text).into_iter();
            (0..n)
                .map(|_| {
                    let mut px = [0u8; 4];
                    for c in px.iter_mut() {
                        *c = u8::try_from(it.next().unwrap()).unwrap();
                    }
                    px
                })
                .collect()
        };
        for (mut got, want) in pixels(inputs).into_iter().zip(pixels(outputs)) {
            if got[3] == 0 {
                got[..3].copy_from_slice(&[128; 3]);
            }
            assert_eq!(got, want);
        }
        n
    };
    assert_eq!(
        check(repo_str!("/reverse/evidence/p0_redeclare_vectors.flat.tsv")),
        8
    );
    assert_eq!(
        check(repo_str!(
            "/reverse/evidence/p0_redeclare_vectors_game.flat.tsv"
        )),
        8
    );
}

fn ymv_fixture(frames: u32, color: [u8; 3], alpha: u8) -> Vec<u8> {
    use yu_format::ymv::{decrypt_in_place, MAGIC};
    let mut color_jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut color_jpeg, 90)
        .encode(
            &image::RgbImage::from_pixel(3, 2, image::Rgb(color)).into_raw(),
            3,
            2,
            image::ExtendedColorType::Rgb8,
        )
        .expect("encode color jpeg");
    let mut alpha_jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut alpha_jpeg, 90)
        .encode(
            &image::GrayImage::from_pixel(3, 2, image::Luma([alpha])).into_raw(),
            3,
            2,
            image::ExtendedColorType::L8,
        )
        .expect("encode alpha jpeg");
    let n = frames as usize;
    let tables_end = 0x20 + n * 12;
    let mut out = Vec::new();
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&frames.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());

    out.extend_from_slice(&3u32.to_le_bytes());

    out.extend_from_slice(&2u32.to_le_bytes());

    out.extend_from_slice(&30u32.to_le_bytes());

    out.extend_from_slice(&0u32.to_le_bytes());
    let mut off = tables_end;
    for _ in 0..n {
        out.extend_from_slice(&(off as u32).to_le_bytes());
        off += color_jpeg.len() + alpha_jpeg.len();
    }
    for _ in 0..n {
        out.extend_from_slice(&(color_jpeg.len() as u32).to_le_bytes());
    }
    for _ in 0..n {
        out.extend_from_slice(&(alpha_jpeg.len() as u32).to_le_bytes());
    }
    for _ in 0..n {
        let mut c = color_jpeg.clone();
        let mut a = alpha_jpeg.clone();
        decrypt_in_place(&mut c);
        decrypt_in_place(&mut a);
        out.extend_from_slice(&c);
        out.extend_from_slice(&a);
    }
    out
}

#[test]
fn movie_frame_composes_color_with_alpha_plane() {
    let mut store = store(
        &[(b"pac/sample2.ymv", ymv_fixture(3, [10, 200, 30], 64))],
        vec![ImageFormat::Png],
    );

    assert!(matches!(
        store.movie_container(b"pac/sample2"),
        MovieSlot::Indexed { .. }
    ));
    let tex = store.resolve_movie(b"pac/sample2", 0).expect("frame 0");
    assert_eq!((tex.width, tex.height), (3, 2));
    let px = tex.pixel(1, 1).expect("pixel");
    assert!((px[0] as i32 - 10).abs() <= 2, "R={}", px[0]);
    assert!((px[1] as i32 - 200).abs() <= 3, "G={}", px[1]);
    assert!((px[2] as i32 - 30).abs() <= 3, "B={}", px[2]);
    assert!((px[3] as i32 - 64).abs() <= 2, "A={}", px[3]);
    assert_eq!(
        store.resolved_path(b"\x00ymv\x00pac/sample2\x00\x00\x00\x00\x00"),
        Some(b"pac/sample2.ymv".as_slice())
    );

    let _ = store.resolve_movie(b"pac/sample2", 0).expect("cached");
    assert_eq!(store.decoded_count(), 1);

    let _ = store.resolve_movie(b"pac/sample2", 2).expect("frame 2");
    assert_eq!(store.decoded_count(), 2);
    assert_eq!(
        store.cache_len(),
        1,
        "movies keep only the latest frame per asset"
    );

    let back = store
        .resolve_movie(b"pac/sample2", 0)
        .expect("frame 0 again");
    assert_eq!((back.width, back.height), (3, 2));
    assert_eq!(store.cache_len(), 1);

    let err = store
        .resolve_movie(b"pac/sample2", 3)
        .expect_err("frame out of range");
    assert_eq!(err.code, code::MOVIE);
}

#[test]
fn movie_missing_asset_reports_missing() {
    let mut store = store(&[], vec![ImageFormat::Png]);
    let err = store
        .resolve_movie(b"pac/none", 0)
        .expect_err("missing movie");
    assert_eq!(err.code, code::MISSING);
    let issues = store.issues();
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].key, b"pac/none".to_vec());
}

fn png_2x1() -> Vec<u8> {
    let img = RgbaImage::from_fn(2, 1, |x, _| {
        if x == 0 {
            Rgba([255, 0, 0, 255])
        } else {
            Rgba([0, 255, 0, 128])
        }
    });
    encode_rgba8(2, 1, img.as_raw())
}

fn png_solid(rgba: [u8; 4]) -> Vec<u8> {
    let img = RgbaImage::from_pixel(2, 1, Rgba(rgba));
    encode_rgba8(2, 1, img.as_raw())
}

fn encode_rgba8(width: u32, height: u32, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = rusty_png::Encoder::new(&mut out, width, height);
    encoder.set_color(rusty_png::ColorType::Rgba);
    encoder.set_depth(rusty_png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("encode fixture png");
    writer.write_image_data(data).expect("encode fixture png");
    writer.finish().expect("encode fixture png");
    out
}

fn store(files: &[(&[u8], Vec<u8>)], order: Vec<ImageFormat>) -> TextureStore {
    let mut source = MemSource::new(Codec::Cp932);
    for (path, bytes) in files {
        source.insert(path, bytes.clone()).expect("insert");
    }
    TextureStore::new(Box::new(source), Codec::Cp932, order)
}

#[derive(Clone)]
struct CountingSource {
    inner: yu_vfs::SharedMem,
    opens: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl DataSource for CountingSource {
    fn open(&self, path: &LookupKey) -> Result<Vec<u8>, Diag> {
        self.opens
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.inner.open(path)
    }

    fn exists(&self, path: &LookupKey) -> bool {
        self.inner.exists(path)
    }

    fn list(&self, path: &LookupKey) -> Result<Vec<yu_vfs::Entry>, Diag> {
        self.inner.list(path)
    }

    fn source_name(&self) -> &str {
        "counting"
    }
}

fn wait_prefetch_idle(store: &mut TextureStore) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        store.drain_prefetch();
        let idle = store
            .prefetch
            .as_ref()
            .is_some_and(|worker| worker.pending.is_empty());
        if idle {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

#[test]
fn prefetch_decodes_off_thread_and_promotes_without_second_decode() {
    let mut store = store(&[(b"img/foo.png", png_2x1())], vec![ImageFormat::Png]);
    store.set_prefetch_enabled(false);
    assert_eq!(
        store.prefetch_request(&[b"img/foo".to_vec()]),
        0,
        "no jobs may be submitted while prefetch is off"
    );
    assert!(!store.prefetch_enabled());

    store.set_prefetch_enabled(true);
    assert!(store.prefetch_enabled());
    assert_eq!(store.prefetch_request(&[b"img/foo".to_vec()]), 1);
    wait_prefetch_idle(&mut store);
    let (hits, dropped, errors, bytes, pending) = store.prefetch_stats();
    assert_eq!((hits, dropped, errors, pending), (0, 0, 0, 0));
    assert!(bytes > 0, "background results must enter the prefetch pool");
    assert_eq!(
        store.cache_len(),
        0,
        "prefetch must not write the main cache early"
    );

    let tex = store.resolve(b"img/foo").expect("resolve");
    assert_eq!((tex.width, tex.height), (2, 1));
    assert_eq!(tex.pixel(0, 0), Some([255, 0, 0, 255]));
    assert_eq!(tex.pixel(1, 0), Some([0, 255, 0, 128]));
    assert_eq!(
        store.resolved_path(b"img/foo"),
        Some(b"img/foo.png".as_slice())
    );
    assert_eq!(store.decoded_count(), 1);
    assert_eq!(store.prefetch_stats().0, 1);
    let _ = store.resolve(b"img/foo").expect("cached");
    assert_eq!(
        store.decoded_count(),
        1,
        "the second lookup must hit the main cache"
    );
}

#[test]
fn upload_warmup_only_promotes_ready_textures_within_budget() {
    let mut store = store(&[(b"img/foo.png", png_2x1())], vec![ImageFormat::Png]);
    store.set_prefetch_enabled(true);
    assert!(!store.try_promote_for_upload(b"img/foo"));
    assert!(!store.try_promote_for_upload(b"missing"));
    assert_eq!(store.cache_len(), 0);
    assert_eq!(store.prefetch_request(&[b"img/foo".to_vec()]), 1);
    wait_prefetch_idle(&mut store);
    store.set_budget_bytes(4);
    assert!(!store.try_promote_for_upload(b"img/foo"));
    assert_eq!(store.cache_len(), 0);
    store.set_budget_bytes(8);
    assert!(store.try_promote_for_upload(b"img/foo"));
    assert!(store.try_promote_for_upload(b"img/foo"));
    assert_eq!(store.decoded_count(), 1);
    assert_eq!(store.resident_bytes(), 8);
}

#[test]
fn prefetch_miss_falls_back_to_sync_load() {
    let mut store = store(&[], vec![ImageFormat::Png]);
    store.set_prefetch_enabled(true);

    assert_eq!(store.prefetch_request(&[b"img/missing".to_vec()]), 0);
    assert!(store.resolve(b"img/missing").is_err());
    assert_eq!(
        store.prefetch_stats().2,
        0,
        "pack read failures must not count as decode failures"
    );
}

#[test]
fn missing_failure_recovers_synchronously_on_a_later_frame() {
    let source = yu_vfs::SharedMem::new(Codec::Cp932);
    let mut store = TextureStore::new(
        Box::new(source.clone()),
        Codec::Cp932,
        vec![ImageFormat::Png],
    );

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
    let mut store = TextureStore::new(
        Box::new(source.clone()),
        Codec::Cp932,
        vec![ImageFormat::Png],
    );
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
    assert_eq!(store.prefetch_stats().0, 1);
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
    assert_eq!(
        store.prefetch_request(&[b"img/a".to_vec(), b"img/b".to_vec()]),
        2
    );
    wait_prefetch_idle(&mut store);
    assert_eq!(
        store.prefetch_stats().3,
        0,
        "over-budget results must not stay in the pool"
    );
    assert!(
        store.prefetch_stats().1 >= 1,
        "over-budget must count as dropped"
    );
    assert_eq!(store.cache_len(), 0);

    let tex = store.resolve(b"img/a").expect("sync fallback");
    assert_eq!(tex.pixel(0, 0), Some([1, 2, 3, 255]));
    assert_eq!(
        store.prefetch_stats().0,
        0,
        "this one is not a prefetch hit"
    );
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
    assert_eq!(
        store.resolved_path(b"img/foo"),
        Some(b"img/foo.png".as_slice())
    );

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
    let missing = sequential
        .resolve(b"missing")
        .expect_err("missing")
        .code
        .to_string();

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
    assert_eq!(
        parallel.resolve(b"missing").expect_err("missing").code,
        missing
    );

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
    let mut store = store(
        &[(b"cgsys/x/tip_s_\xa3\xaf.png", png_2x1())],
        vec![ImageFormat::Png],
    );
    let tex = store
        .resolve(b"cgsys/x/tip_s_\x81\x5e")
        .expect("fallback hit");
    assert_eq!(tex.width, 2);
    assert_eq!(
        store.resolved_path(b"cgsys/x/tip_s_\x81\x5e"),
        Some(b"cgsys/x/tip_s_\xa3\xaf.png".as_slice())
    );
    assert_eq!(store.name_fallback_hits(), 1);
}

#[test]
fn missing_asset_reports_same_name_in_other_encoding_when_fallback_off() {
    let mut store = store(
        &[(b"cgsys/x/tip_s_\xa3\xaf.png", png_2x1())],
        vec![ImageFormat::Png],
    );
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
        &[
            (b"broken.png", b"not a png".to_vec()),
            (b"broken.bmp", png_2x1()),
        ],
        vec![ImageFormat::Png, ImageFormat::Bmp],
    );
    let err = store.resolve(b"broken").expect_err("decode must fail");
    assert_eq!(err.code, code::DECODE);
    assert_eq!(store.decoded_count(), 0);
}

#[test]
fn decode_failure_is_not_read_again_on_a_later_frame() {
    let inner = yu_vfs::SharedMem::new(Codec::Cp932);
    inner
        .insert(b"broken.png", b"not a png".to_vec())
        .expect("insert");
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
    let black = store
        .resolve_ref(&TextureRef::SolidBlack1x1)
        .expect("solid");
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
    let mut store = TextureStore::new(
        Box::new(MemSource::new(Codec::Cp932)),
        Codec::Cp932,
        Vec::new(),
    );
    let assets = store.resident_assets();
    assert!(!assets.has_alpha_channel(b"movie"));

    store.insert_rgba_with_alpha_channel(b"movie", 1, 1, vec![1, 2, 3, 4]);
    assert!(assets.has_alpha_channel(b"movie"));
    assert_eq!(
        store.resolve_shared(b"movie").unwrap().rgba,
        vec![1, 2, 3, 4]
    );

    store.insert_rgba(b"movie", 1, 1, vec![5, 6, 7, 255]);
    assert!(!assets.has_alpha_channel(b"movie"));
}

#[test]
fn published_pixels_are_adopted_without_a_decode() {
    let mut store = TextureStore::new(
        Box::new(MemSource::new(Codec::Cp932)),
        Codec::Cp932,
        Vec::new(),
    );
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
    let mut store = TextureStore::new(
        Box::new(MemSource::new(Codec::Cp932)),
        Codec::Cp932,
        Vec::new(),
    );

    assert!(store
        .insert_rgba(b"movie", 1, 1, vec![1, 2, 3, 4])
        .is_none());
    let spare = store.insert_rgba(b"movie", 1, 1, vec![5, 6, 7, 8]);
    assert_eq!(spare.as_deref(), Some(&[1u8, 2, 3, 4][..]));
    let texture = store.resolve_shared(b"movie").expect("texture");
    assert_eq!(texture.rgba, vec![5, 6, 7, 8]);
}
