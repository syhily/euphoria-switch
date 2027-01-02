use yu_gfx::ImageFormat;
use yu_gfx::TextureRef;
use yu_gfx::surface::Texture;
use yu_render::core::texture::DECODE;
use yu_render::core::texture::MISSING;
use yu_render::core::texture::SOLID_BLACK_PX;
use yu_render::core::texture::TextureStore;
use yu_render::core::texture::UNSUPPORTED;
use yu_vfs::MemSource;

use crate::texture::fixtures::CountingSource;
use crate::texture::fixtures::png_2x1;
use crate::texture::fixtures::png_solid;
use crate::texture::fixtures::png_solid_size;
use crate::texture::fixtures::store;
use crate::texture::fixtures::store_with_tuning;

#[test]
fn preload_batch_survives_budget_until_next_frame() {
    const MB: usize = 1024 * 1024;
    let mut store = store_with_tuning(
        &[
            (b"a/img.png", png_solid_size(512, 512, [1, 2, 3, 255])),
            (b"b/img.png", png_solid_size(512, 512, [4, 5, 6, 255])),
        ],
        vec![ImageFormat::Png],
        yu_render::core::RenderTuning {
            asset_cache_mb: 1,
            ..yu_render::core::RenderTuning::default()
        },
    );
    store.preload_parallel(&[b"a/img".to_vec(), b"b/img".to_vec()]);
    assert_eq!(
        store.resident_bytes(),
        2 * MB,
        "warmup allows temporary over-budget within the frame"
    );

    store.begin_frame();
    assert!(store.cached(b"a/img"));
    assert!(store.cached(b"b/img"));
    assert_eq!(store.resident_bytes(), 2 * MB);

    store.begin_frame();
    assert!(!store.cached(b"a/img"));
    assert!(store.cached(b"b/img"));
    assert_eq!(store.resident_bytes(), MB);
}

#[test]
fn evicting_another_stores_copy_preserves_live_ui_alpha() {
    let key = b"ui/window";
    let files = [(b"ui/window.png".as_slice(), png_solid([128, 128, 128, 0]))];
    for preload_first in [false, true] {
        let mut renderer = store(&files, vec![ImageFormat::Png]);
        let mut auxiliary = store_with_tuning(
            &files,
            vec![ImageFormat::Png],
            yu_render::core::RenderTuning {
                asset_cache_mb: 1,
                ..Default::default()
            },
        );
        let shared = renderer.resident_assets();
        auxiliary.set_resident_assets(shared.clone());
        if preload_first {
            auxiliary.preload_parallel(&[key.to_vec()]);
        }
        renderer.preload_parallel(&[key.to_vec()]);
        if !preload_first {
            auxiliary.preload_parallel(&[key.to_vec()]);
        }
        let pixels = renderer.resolve_shared(key, yu_gfx::HoldKind::Transient).unwrap();
        assert!(!pixels.ptr_eq(&auxiliary.resolve_shared(key, yu_gfx::HoldKind::Transient).unwrap()));
        assert!(renderer.has_alpha_channel(key));
        auxiliary.begin_frame();
        auxiliary.insert_rgba(b"choice", 512, 512, vec![0; 512 * 512 * 4]);
        auxiliary.begin_frame();
        assert!(!auxiliary.cached(key));
        assert!(renderer.has_alpha_channel(key), "renderer still holds the UI texture");
        assert!(shared.has_alpha_channel(b"ui/window.png"));
        if preload_first {
            assert!(pixels.ptr_eq(&shared.shared(key).unwrap()));
        }
        assert_eq!(renderer.decoded_count(), 1);
    }
}

#[test]
fn cached_assets_keep_their_alpha_flag_when_the_shared_set_is_replaced() {
    use yu_render::core::test_support::resolved_alpha_channel;

    let files = [(b"ui/window.png".as_slice(), png_solid([128, 128, 128, 0]))];
    let mut store = store(&files, vec![ImageFormat::Png]);
    store.insert_rgba_with_alpha_channel(b"movie", 1, 1, vec![1, 2, 3, 4]);
    assert!(resolved_alpha_channel(&mut store, b"ui/window"));
    let shared = yu_gfx::ResidentAssets::default();
    store.set_resident_assets(shared.clone());
    assert!(
        resolved_alpha_channel(&mut store, b"ui/window"),
        "a restart hands the renderer a fresh shared set; the cached entry still knows its alpha"
    );
    assert!(resolved_alpha_channel(&mut store, b"movie"));
    assert!(shared.has_alpha_channel(b"ui/window.png"));
    assert!(shared.shared(b"ui/window").is_some(), "the held pixels are republished");
}

#[test]
fn missing_asset_has_diag_and_issue() {
    let mut store = store(&[], vec![ImageFormat::Png, ImageFormat::Bmp]);
    let err = store.resolve(b"nope").expect_err("must fail");
    assert_eq!(err.code, MISSING);
    let issues = store.issues();
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].key, b"nope");
    assert_eq!(issues[0].code, MISSING);

    assert!(issues[0].detail.contains("tried 3 candidates"));
}

#[test]
fn exact_asset_name_resolves_without_fallback() {
    let mut store = store(
        &[
            (b"cgsys/x/tip_s_\xa3\xaf.png", png_solid([1, 2, 3, 255])),
            (b"cgsys/x/tip_s_\x81\x5e.png", png_solid([4, 5, 6, 255])),
        ],
        vec![ImageFormat::Png],
    );
    let tex = store.resolve(b"cgsys/x/tip_s_\x81\x5e").expect("exact");
    assert_eq!(tex.pixel(0, 0), Some([4, 5, 6, 255]));
}

#[test]
fn decode_failure_is_terminal_for_first_hit() {
    let mut store = store(
        &[(b"broken.png", b"not a png".to_vec()), (b"broken.bmp", png_2x1())],
        vec![ImageFormat::Png, ImageFormat::Bmp],
    );
    let err = store.resolve(b"broken").expect_err("decode must fail");
    assert_eq!(err.code, DECODE);
    assert_eq!(store.decoded_count(), 0);
}

#[test]
fn decode_failure_is_not_read_again_on_a_later_frame() {
    let inner = yu_vfs::SharedMem::new();
    inner.insert(b"broken.png", b"not a png".to_vec()).expect("insert");
    let opens = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let source = CountingSource {
        inner,
        opens: std::sync::Arc::clone(&opens),
    };
    let mut store = TextureStore::new(Box::new(source), vec![ImageFormat::Png]);

    assert!(store.resolve(b"broken").is_err());
    store.begin_frame();
    assert!(store.resolve(b"broken").is_err());
    assert_eq!(opens.load(std::sync::atomic::Ordering::Relaxed), 1);
}

#[test]
fn psb_is_reported_as_unsupported() {
    let mut store = store(&[(b"cg/x.psb", vec![0u8; 4])], vec![ImageFormat::Psb]);
    let err = store.resolve(b"cg/x").expect_err("psb unsupported");
    assert_eq!(err.code, UNSUPPORTED);
    assert_eq!(store.issues()[0].code, UNSUPPORTED);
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
        TextureRef::Offscreen(yu_gfx::LayerId::new(b":/W0/X")),
    ] {
        let err = store.resolve_ref(&texture).expect_err("unsupported");
        assert_eq!(err.code, UNSUPPORTED);
    }
    assert!(
        store.issues().is_empty(),
        "non-asset refs do not enter the missing list"
    );
}

#[test]
fn resident_assets_track_source_alpha_channel() {
    let mut store = TextureStore::new(Box::new(MemSource::new()), Vec::new());
    let assets = store.resident_assets();
    assert!(!assets.has_alpha_channel(b"movie"));

    store.insert_rgba_with_alpha_channel(b"movie", 1, 1, vec![1, 2, 3, 4]);
    assert!(assets.has_alpha_channel(b"movie"));
    assert_eq!(
        store
            .resolve_shared(b"movie", yu_gfx::HoldKind::Transient)
            .unwrap()
            .get()
            .rgba,
        vec![1, 2, 3, 4]
    );

    store.insert_rgba(b"movie", 1, 1, vec![5, 6, 7, 255]);
    assert!(!assets.has_alpha_channel(b"movie"));
}

#[test]
fn published_pixels_are_adopted_without_a_decode() {
    let mut store = TextureStore::new(Box::new(MemSource::new()), Vec::new());
    assert!(store.resolve_shared(b"late.png", yu_gfx::HoldKind::Transient).is_err());
    let pixels = yu_gfx::Pixels::new(Texture {
        width: 2,
        height: 1,
        rgba: vec![9, 8, 7, 255, 6, 5, 4, 255],
    });
    store
        .resident_assets()
        .publish(std::rc::Rc::from(b"late.png".as_slice()), &pixels);
    let adopted = store
        .load_shared(b"late.png", yu_gfx::HoldKind::Transient)
        .expect("adopted");
    assert!(adopted.ptr_eq(&pixels));
    assert_eq!(store.decoded_count(), 0);
    let again = store
        .load_shared(b"late.png", yu_gfx::HoldKind::Transient)
        .expect("cached");
    assert!(again.ptr_eq(&pixels));
    assert!(store.load_shared(b"absent.png", yu_gfx::HoldKind::Transient).is_none());
}

#[test]
fn insert_rgba_returns_replaced_buffer() {
    let mut store = TextureStore::new(Box::new(MemSource::new()), Vec::new());

    assert!(store.insert_rgba(b"movie", 1, 1, vec![1, 2, 3, 4]).is_none());
    let spare = store.insert_rgba(b"movie", 1, 1, vec![5, 6, 7, 8]);
    assert_eq!(spare.as_deref(), Some(&[1u8, 2, 3, 4][..]));
    let texture = store
        .resolve_shared(b"movie", yu_gfx::HoldKind::Transient)
        .expect("texture");
    assert_eq!(texture.get().rgba, vec![5, 6, 7, 8]);
}

#[test]
fn repeated_batches_reuse_persistent_preload_pool() {
    let files = [
        (b"a/1.png".as_slice(), png_solid([1, 2, 3, 255])),
        (b"a/2.png", png_solid([4, 5, 6, 255])),
        (b"b/1.png", png_solid([7, 8, 9, 255])),
        (b"b/2.png", png_solid([10, 11, 12, 255])),
    ];
    let mut store = store(&files, vec![ImageFormat::Png]);
    for round in 0..20 {
        store.preload_parallel(&[b"a/1".to_vec(), b"a/2".to_vec()]);
        assert!(store.resident(b"a/1"));
        assert!(store.resident(b"a/2"));
        store.begin_frame();
        store.preload_parallel(&[b"b/1".to_vec(), b"b/2".to_vec()]);
        assert!(store.resident(b"b/1"));
        assert!(store.resident(b"b/2"));
        store.begin_frame();
        assert!(round < 20);
    }
}

struct SlowMixSource {
    inner: yu_vfs::MemSource,
    slow_name: Vec<u8>,
}

impl yu_vfs::DataSource for SlowMixSource {
    fn open(&self, path: &yu_vfs::LookupKey) -> Result<Vec<u8>, yu_diag::Diag> {
        if path.as_bytes().ends_with(&self.slow_name) {
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        self.inner.open(path)
    }

    fn exists(&self, path: &yu_vfs::LookupKey) -> bool {
        self.inner.exists(path)
    }

    fn list(&self, path: &yu_vfs::LookupKey) -> Result<Vec<yu_vfs::Entry>, yu_diag::Diag> {
        self.inner.list(path)
    }

    fn source_name(&self) -> &str {
        "slow-mix"
    }
}

#[test]
fn parallel_preload_staggered_workers_never_mix_keys_across_jobs() {
    let mut mem = yu_vfs::MemSource::new();
    let mut expected: Vec<(Vec<u8>, [u8; 4])> = Vec::new();
    let mut keys: Vec<Vec<u8>> = Vec::new();
    for i in 0..16u8 {
        let color = [
            i.wrapping_mul(17).wrapping_add(5),
            220u8.wrapping_sub(i * 7),
            i.wrapping_mul(31).wrapping_add(11),
            255,
        ];
        let rel = format!("pkg/c{i:02}.png");
        let lookup = format!("pkg/c{i:02}");
        mem.insert(rel.as_bytes(), png_solid_size(32, 32, color)).unwrap();
        expected.push((lookup.as_bytes().to_vec(), color));
        keys.push(lookup.into_bytes());
    }
    let slow_name = b"c03.png".to_vec();
    let mut store = TextureStore::new_with_tuning(
        Box::new(SlowMixSource { inner: mem, slow_name }),
        vec![ImageFormat::Png],
        yu_render::core::RenderTuning {
            prefetch: true,
            prefetch_mb: 8,
            asset_cache_mb: 32,
            ..Default::default()
        },
    );
    store.preload_parallel(&keys);
    store.preload_parallel(&keys[..8]);

    for (key, rgba) in &expected {
        let tex = store.resolve(key).expect("preloaded asset resolves");
        assert_eq!(
            &tex.rgba[..4],
            rgba.as_slice(),
            "asset {:?} received wrong pixels",
            String::from_utf8_lossy(key)
        );
    }
}
