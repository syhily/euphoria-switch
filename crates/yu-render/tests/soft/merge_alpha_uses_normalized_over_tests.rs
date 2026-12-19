use blur5_is_alpha_only_mask_tests::merge_reference;
use blur5_is_alpha_only_mask_tests::merge_reference_layers;
use yu_render::soft::imagefilters::*;
use yu_render::soft::texture::Texture;

use super::*;

#[test]
fn merge_alpha_uses_normalized_over() {
    let mut lower = Texture {
        width: 1,
        height: 1,
        rgba: vec![0, 0, 0, 128],
    };
    let upper = Texture {
        width: 1,
        height: 1,
        rgba: vec![255, 0, 0, 160],
    };
    apply_merge(&mut lower, &upper, false);
    let expected = ((160u32 * 255 + 128 * (255 - 160) + 127) / 255) as u8;
    assert_eq!(lower.rgba[3], expected);

    assert_eq!(expected, 208);
}

#[test]
fn layer_alpha_is_the_source_blend_strength() {
    let mk = || {
        (
            Texture {
                width: 1,
                height: 1,
                rgba: vec![40, 120, 200, 255],
            },
            Texture {
                width: 1,
                height: 1,
                rgba: vec![220, 30, 20, 128],
            },
        )
    };
    let run = |l: u32| {
        let (mut lo, up) = mk();
        apply_merge_layers(&mut lo, &up, false, l, 256);
        lo.rgba
    };

    let full = run(256);
    let half = run(128);
    let none = run(0);

    assert_eq!(full[..3], [130, 75, 110], "srcA=256 should be the standard over");

    assert_eq!(none, [40, 120, 200, 255], "srcA=0 ⇒ lower layer unchanged");

    assert_eq!(half[..3], [85, 97, 155], "srcA=128 ⇒ half strength");
    assert_eq!(half[3], 255, "opaque lower layer ⇒ alpha is always 255");

    assert!(
        full[1] < half[1] && half[1] < none[1],
        "the green channel must be monotonic in layer alpha: full={} half={} none={}",
        full[1],
        half[1],
        none[1]
    );

    let (mut lo, up) = mk();
    apply_merge_layers(&mut lo, &up, false, 128, 256);
    assert_eq!(lo.rgba[3], 255, "opaque lower layer ⇒ a' is always 255");

    let mut cleared = Texture {
        width: 1,
        height: 1,
        rgba: vec![0, 0, 0, 0],
    };
    apply_merge_layers(&mut cleared, &up, false, 128, 256);
    assert_eq!(cleared.rgba[3], 64, "a' = ((128−0)·128)>>8 = 64");
}

#[test]
fn layer_alpha_256_is_bit_identical_to_plain_merge() {
    for (lower_a, upper_a) in [(255u8, 255u8), (255, 128), (128, 200), (0, 137), (37, 219)] {
        for merge2 in [false, true] {
            let lower = Texture {
                width: 1,
                height: 1,
                rgba: vec![41, 122, 203, lower_a],
            };
            let upper = Texture {
                width: 1,
                height: 1,
                rgba: vec![219, 33, 21, upper_a],
            };
            let mut plain = lower.clone();
            apply_merge(&mut plain, &upper, merge2);
            let mut layered = lower.clone();
            apply_merge_layers(&mut layered, &upper, merge2, 256, 256);
            assert_eq!(
                plain.rgba, layered.rgba,
                "lower_a={lower_a} upper_a={upper_a} merge2={merge2}"
            );
        }
    }
}

#[test]
fn merge_span_optimization_holds_with_layer_alpha() {
    let mut seed = 0x5eed_1234_9876_abcdu64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for case in 0..48 {
        let (lw, lh) = (6 + (next() % 7) as u32, 5 + (next() % 5) as u32);
        let (uw, uh) = (8 + (next() % 5) as u32, 6 + (next() % 4) as u32);
        let mut lower = Texture {
            width: lw,
            height: lh,
            rgba: vec![0; (lw * lh * 4) as usize],
        };
        let mut upper = Texture {
            width: uw,
            height: uh,
            rgba: vec![0; (uw * uh * 4) as usize],
        };
        for byte in lower.rgba.iter_mut() {
            *byte = (next() % 256) as u8;
        }

        for y in 0..uh {
            for x in 0..uw {
                let i = ((y * uw + x) * 4) as usize;
                let inside = y >= uh / 3 && y < uh - uh / 3 && x >= uw / 3 && x < uw - uw / 3;
                if inside {
                    upper.rgba[i] = (next() % 256) as u8;
                    upper.rgba[i + 1] = (next() % 256) as u8;
                    upper.rgba[i + 2] = (next() % 256) as u8;
                    upper.rgba[i + 3] = (next() % 256) as u8;
                }
            }
        }
        for (src_la, dst_la) in [(256u32, 256u32), (256, 128), (128, 256), (200, 64), (0, 96)] {
            for merge2 in [false, true] {
                let expected = merge_reference_layers(&lower, &upper, merge2, src_la, dst_la);
                let mut actual = lower.clone();
                apply_merge_layers(&mut actual, &upper, merge2, src_la, dst_la);
                assert_eq!(
                    actual, expected,
                    "case {case} merge2={merge2} src_la={src_la} dst_la={dst_la}"
                );
            }
        }
    }
}

#[test]
fn merge_span_optimization_is_bit_exact() {
    let mut seed = 0x0bad_f00d_dead_beefu64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for case in 0..64 {
        let lw = 1 + (next() % 31) as u32;
        let lh = 1 + (next() % 23) as u32;
        let uw = 1 + (next() % 35) as u32;
        let uh = 1 + (next() % 27) as u32;
        let mut lower = Texture {
            width: lw,
            height: lh,
            rgba: vec![0; (lw * lh * 4) as usize],
        };
        let mut upper = Texture {
            width: uw,
            height: uh,
            rgba: vec![0; (uw * uh * 4) as usize],
        };
        for byte in lower.rgba.iter_mut() {
            *byte = (next() % 256) as u8;
        }
        for byte in upper.rgba.iter_mut() {
            *byte = (next() % 256) as u8;
        }

        if case % 2 == 0 {
            let y = (next() % uh as u64) as usize;
            for byte in &mut upper.rgba[y * uw as usize * 4..(y + 1) * uw as usize * 4] {
                *byte = 0;
            }
        }
        for merge2 in [false, true] {
            let expected = merge_reference(&lower, &upper, merge2);
            let mut actual = lower.clone();
            apply_merge(&mut actual, &upper, merge2);
            assert_eq!(
                actual, expected,
                "case {case} merge2={merge2} (lower {lw}x{lh}, upper {uw}x{uh})"
            );
        }
    }
}

pub fn grid(w: u32, h: u32) -> Texture {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            rgba.extend_from_slice(&[(x as u8) * 10, (y as u8) * 10, 7, 200]);
        }
    }
    Texture {
        width: w,
        height: h,
        rgba,
    }
}

pub fn px_at(t: &Texture, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * t.width + x) * 4) as usize;
    [t.rgba[i], t.rgba[i + 1], t.rgba[i + 2], t.rgba[i + 3]]
}

#[test]
fn diffusion_applies_two_pass_permutation_with_msvc_rand() {
    let mut seed = 1u32;
    let mut t = grid(2, 2);
    apply_diffusion(&mut t, 2, &mut seed);
    assert_eq!(px_at(&t, 0, 0), [0, 0, 7, 200], "P00 stays in place");
    assert_eq!(px_at(&t, 1, 0), [10, 10, 7, 200], "P11 lands at (1,0)");
    assert_eq!(px_at(&t, 0, 1), [0, 10, 7, 200], "P01 stays in place");
    assert_eq!(px_at(&t, 1, 1), [10, 0, 7, 200], "P10 lands at (1,1)");
    assert!(
        t.rgba.chunks_exact(4).all(|p| p[3] == 200),
        "DIFFUSION swaps RGB only; alpha stays"
    );
}

#[test]
fn diffusion_below_two_is_identity() {
    let base = grid(3, 3);
    let mut seed = 1u32;
    let mut t = base.clone();
    apply_diffusion(&mut t, 1, &mut seed);
    assert_eq!(t.rgba, base.rgba);
    let mut t = base.clone();
    apply_diffusion(&mut t, 0, &mut seed);
    assert_eq!(t.rgba, base.rgba);
}

#[test]
fn whirlpool_rotates_by_radius_table() {
    let mut t = grid(5, 5);
    apply_whirlpool(&mut t, 900);
    let base = grid(5, 5);
    assert_eq!(px_at(&t, 2, 2), [20, 20, 7, 200], "the center stays in place");
    assert_eq!(px_at(&t, 3, 2), px_at(&base, 2, 2), "(3,2) ← (2,2)");
    assert_eq!(px_at(&t, 4, 2), px_at(&base, 3, 3), "(4,2) ← (3,3)");
    assert_eq!(px_at(&t, 2, 3), px_at(&base, 1, 2), "(2,3) ← (1,2)");
    assert_eq!(px_at(&t, 0, 0), px_at(&base, 2, 0), "(0,0) ← (2,0)");
}

#[test]
fn whirlpool_zero_progress_is_identity() {
    let base = grid(5, 5);
    let mut t = base.clone();
    apply_whirlpool(&mut t, 0);
    assert_eq!(t.rgba, base.rgba);
}

#[test]
fn raster_horizontal_shifts_row_by_sin() {
    let mut t = grid(5, 1);
    apply_raster(&mut t, 2, 60, RasterAxis::Horizontal);
    let base = grid(5, 1);
    assert_eq!(px_at(&t, 0, 0), px_at(&base, 1, 0));
    assert_eq!(px_at(&t, 1, 0), px_at(&base, 2, 0));
    assert_eq!(px_at(&t, 2, 0), px_at(&base, 3, 0));
    assert_eq!(px_at(&t, 3, 0), px_at(&base, 3, 0), "clamped to x1-1");
    assert_eq!(
        px_at(&t, 4, 0),
        px_at(&base, 3, 0),
        "the last column clamps to x1-1 as well"
    );
}
