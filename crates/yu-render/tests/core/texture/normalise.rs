use yu_gfx::ImageFormat;
use yu_render::core::texture::MISSING;
use yu_render::core::texture::MOVIE;
use yu_render::core::texture::MovieSlot;
use yu_render::core::texture::PrefetchStats;
use yu_test_support::evidence::get;
use yu_test_support::evidence::ints;
use yu_test_support::evidence::rows;
use yu_test_support::repo_str;

use crate::texture::fixtures::png_2x1;
use crate::texture::fixtures::png_solid_size;
use crate::texture::fixtures::store;
use crate::texture::fixtures::store_with_tuning;
use crate::texture::fixtures::wait_prefetch_idle;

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
    assert_eq!(check(repo_str!("/reverse/evidence/p0_redeclare_vectors.flat.tsv")), 8);
    assert_eq!(
        check(repo_str!("/reverse/evidence/p0_redeclare_vectors_game.flat.tsv")),
        8
    );
}

fn ymv_fixture(frames: u32, color: [u8; 3], alpha: u8) -> Vec<u8> {
    use yu_format::movie::ymv::MAGIC;
    use yu_format::movie::ymv::decrypt_in_place;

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
    let frame0_key = b"\x00ymv\x00pac/sample2\x00\x00\x00\x00\x00";
    let frame2_key = b"\x00ymv\x00pac/sample2\x00\x02\x00\x00\x00";
    assert!(store.cached(frame0_key), "resolved movie frame enters the cache");

    let _ = store.resolve_movie(b"pac/sample2", 0).expect("cached");
    assert_eq!(store.decoded_count(), 1);

    let _ = store.resolve_movie(b"pac/sample2", 2).expect("frame 2");
    assert_eq!(store.decoded_count(), 2);
    assert!(!store.cached(frame0_key), "movies keep only the latest frame per asset");
    assert!(store.cached(frame2_key));

    let back = store.resolve_movie(b"pac/sample2", 0).expect("frame 0 again");
    assert_eq!((back.width, back.height), (3, 2));
    assert!(!store.cached(frame2_key));
    assert!(store.cached(frame0_key));

    let err = store.resolve_movie(b"pac/sample2", 3).expect_err("frame out of range");
    assert_eq!(err.code, MOVIE);
}

#[test]
fn movie_missing_asset_reports_missing() {
    let mut store = store(&[], vec![ImageFormat::Png]);
    let err = store.resolve_movie(b"pac/none", 0).expect_err("missing movie");
    assert_eq!(err.code, MISSING);
    let issues = store.issues();
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].key, b"pac/none".to_vec());
}

#[test]
fn prefetch_decodes_off_thread_and_promotes_without_second_decode() {
    let mut no_prefetch = store(&[(b"img/foo.png", png_2x1())], vec![ImageFormat::Png]);
    assert_eq!(
        no_prefetch.prefetch_request(&[b"img/foo".to_vec()]),
        0,
        "no jobs may be submitted while prefetch is off"
    );
    assert!(!no_prefetch.prefetch_enabled());

    let mut store = store_with_tuning(
        &[(b"img/foo.png", png_2x1())],
        vec![ImageFormat::Png],
        yu_render::core::RenderTuning {
            prefetch: true,
            ..yu_render::core::RenderTuning::default()
        },
    );
    assert!(store.prefetch_enabled());
    assert_eq!(store.prefetch_request(&[b"img/foo".to_vec()]), 1);
    wait_prefetch_idle(&mut store);
    let PrefetchStats {
        hits,
        dropped,
        yielded,
        errors,
        bytes,
        pending,
        in_flight_bytes,
    } = store.prefetch_stats();
    assert_eq!(
        (hits, dropped, yielded, errors, pending, in_flight_bytes),
        (0, 0, 0, 0, 0, 0)
    );
    assert!(bytes > 0, "background results must enter the prefetch pool");
    assert!(
        !store.cached(b"img/foo"),
        "prefetch must not write the main cache early"
    );

    let tex = store.resolve(b"img/foo").expect("resolve");
    assert_eq!((tex.width, tex.height), (2, 1));
    assert_eq!(tex.pixel(0, 0), Some([255, 0, 0, 255]));
    assert_eq!(tex.pixel(1, 0), Some([0, 255, 0, 128]));
    assert_eq!(store.decoded_count(), 1);
    assert_eq!(store.prefetch_stats().hits, 1);
    let _ = store.resolve(b"img/foo").expect("cached");
    assert_eq!(store.decoded_count(), 1, "the second lookup must hit the main cache");
}

#[test]
fn upload_warmup_only_promotes_ready_textures_within_budget() {
    let files = [(b"img/foo.png".as_slice(), png_solid_size(600, 600, [1, 2, 3, 255]))];
    let mut store = store_with_tuning(
        &files,
        vec![ImageFormat::Png],
        yu_render::core::RenderTuning {
            prefetch: true,
            asset_cache_mb: 1,
            ..yu_render::core::RenderTuning::default()
        },
    );
    assert!(!store.try_promote_for_upload(b"img/foo"));
    assert!(!store.try_promote_for_upload(b"missing"));
    assert!(!store.cached(b"img/foo"));
    assert_eq!(store.prefetch_request(&[b"img/foo".to_vec()]), 1);
    wait_prefetch_idle(&mut store);
    assert!(!store.try_promote_for_upload(b"img/foo"));
    assert!(!store.cached(b"img/foo"));
    store.begin_frame();

    let mut roomy = store_with_tuning(
        &files,
        vec![ImageFormat::Png],
        yu_render::core::RenderTuning {
            prefetch: true,
            asset_cache_mb: 2,
            ..yu_render::core::RenderTuning::default()
        },
    );
    assert_eq!(roomy.prefetch_request(&[b"img/foo".to_vec()]), 1);
    wait_prefetch_idle(&mut roomy);
    assert!(roomy.try_promote_for_upload(b"img/foo"));
    assert!(roomy.try_promote_for_upload(b"img/foo"));
    assert_eq!(roomy.decoded_count(), 1);
    assert_eq!(roomy.resident_bytes(), 600 * 600 * 4);
}
