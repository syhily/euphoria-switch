use yu_gfx::layer::*;
use yu_gfx::surface::composite::{blend_channel_shader, mul255};
use yu_test_support::evidence;
#[test]
fn transition_mask_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;
    let sdk = evidence!("p0_transition_mask_vectors.flat.tsv");
    let game = evidence!("p0_transition_mask_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("p0_transition_mask_vectors_game_diff.flat.tsv");
    for case in [
        "lut_and_polarity",
        "kernel_edges",
        "mid_channel_and_ctor_defaults",
    ] {
        assert_eq!(get(&diff, &format!("{case}.identical")), "true", "{case}");
    }
    assert_eq!(get(&diff, "identical_cases"), "3");
}

#[test]
fn mask_transition_normal_matches_kernel_edges_evidence() {
    use yu_test_support::evidence::{get, int, nested_u8};
    let evidence = evidence!("p0_transition_mask_vectors_game.flat.tsv");
    let mask_flat = nested_u8(get(&evidence, "kernel_edges.t128_ta65_a256_op.mask"));
    let masks: Vec<[u8; 4]> = mask_flat
        .chunks_exact(4)
        .map(|m| [m[0], m[1], m[2], m[3]])
        .collect();
    for tag in [
        "t128_ta65_a256_op",
        "t128_ta65_a128_op",
        "t128_ta65_a256_op_alpha",
        "t128_ta65_a256_al",
        "t128_ta65_a128_al",
        "t192_ta65_a256_op",
    ] {
        let base = format!("kernel_edges.{tag}");
        let field = |name: &str| int(get(&evidence, &format!("{base}.params.{name}")));
        let (t, ta, la, pixel_alpha) = (
            field("progress") as i16,
            field("softness") as i16,
            field("layer_a") as i16,
            field("flag7e") == 1,
        );
        assert_eq!(
            get(&evidence, &format!("{base}.job")),
            if pixel_alpha { "\"0x68\"" } else { "\"0x66\"" }
        );
        let dst = nested_u8(get(&evidence, &format!("{base}.dst")));
        let src = nested_u8(get(&evidence, &format!("{base}.src")));
        let pixels = nested_u8(get(&evidence, &format!("{base}.pixels")));
        for (i, m) in masks.iter().enumerate() {
            let out = mask_transition_normal(
                [dst[2], dst[1], dst[0], dst[3]],
                [src[2], src[1], src[0], src[3]],
                [m[2], m[1], m[0], m[3]],
                t,
                ta,
                la,
                pixel_alpha,
            )
            .unwrap();
            let expected = [
                pixels[i * 4 + 2],
                pixels[i * 4 + 1],
                pixels[i * 4],
                pixels[i * 4 + 3],
            ];
            assert_eq!(out, expected, "{tag} pixel {i}");
        }
    }
}

#[test]
fn transition_mask_lut_and_pixels_match_0474() {
    use yu_test_support::evidence::{get, int, nested_u8};
    let evidence = evidence!("p0_transition_mask_vectors.flat.tsv");
    assert_eq!(
        int(get(
            &evidence,
            "lut_and_polarity.total_lut_entries_verified"
        )),
        17920
    );
    let raw = |m: i32, t: i32, ta: i32| -> i32 {
        if ta >= 256 {
            if m < 256 - t {
                0
            } else {
                256
            }
        } else {
            ((m * ta) / 2 + (ta / 2) * t - 128 * ta + t).min(255) + 1
        }
    };
    let lut = |m: i32, t: i32, ta: i32, la: i32| -> i32 { (raw(m, t, ta) * la) >> 8 };
    let dst = [20u8, 40, 60];
    let src = [220u8, 200, 180];
    let mask: [[u8; 3]; 4] = [[0, 0, 255], [64, 0, 191], [128, 0, 127], [255, 0, 0]];
    let mut exact = 0;
    let mut off_by_one = 0;
    for key in [
        "t128_ta0_a256",
        "t128_ta64_a256",
        "t128_ta128_a256",
        "t128_ta256_a256",
        "t64_ta64_a256",
        "t192_ta64_a256",
        "t128_ta64_a128",
    ] {
        let base = format!("lut_and_polarity.samples.{key}");
        let parts: Vec<i32> = key
            .trim_start_matches('t')
            .split("_")
            .map(|p| {
                p.trim_start_matches("ta")
                    .trim_start_matches("a")
                    .parse()
                    .unwrap()
            })
            .collect();
        let (t, ta, la) = (parts[0], parts[1], parts[2]);
        let samples: Vec<i32> = get(&evidence, &format!("{base}.lut_samples_0_64_128_255"))
            .trim()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .split(',')
            .map(|v| v.trim().parse().unwrap())
            .collect();
        for (i, m) in [0, 64, 128, 255].iter().enumerate() {
            assert_eq!(lut(*m, t, ta, la), samples[i], "{key} lut[{m}]");
        }
        let pixels: Vec<[u8; 4]> =
            nested_u8(get(&evidence, &format!("{base}.pixels_b_0_64_128_255")))
                .chunks(4)
                .map(|c| [c[0], c[1], c[2], c[3]])
                .collect();
        for (i, m) in mask.iter().enumerate() {
            let mut out = [0u8; 4];
            let per_channel = la >= 256 && ta > 0 && ta < 256;
            if let Some(exact) = mask_transition_normal(
                [dst[2], dst[1], dst[0], 255],
                [src[2], src[1], src[0], 255],
                [m[2], m[1], m[0], 255],
                t as i16,
                ta as i16,
                la as i16,
                false,
            ) {
                out = [exact[2], exact[1], exact[0], exact[3]];
            } else {
                for c in 0..3 {
                    let engine_byte = if per_channel { c } else { 0 };
                    let coverage = mul255(
                        255,
                        mask_transition_alpha(m[engine_byte], t as i16, ta as i16, la as i16),
                    );
                    out[c] = blend_channel_shader(dst[c], src[c], coverage, BlendMode::Normal);
                }
                out[3] = 255;
            }
            if out == pixels[i] {
                exact += 1;
            } else {
                let delta: Vec<i32> = (0..3)
                    .map(|c| i32::from(out[c]) - i32::from(pixels[i][c]))
                    .collect();
                assert!(
                    delta.iter().all(|d| d.abs() <= 1),
                    "{key} pixel {i}: {out:?} vs {:?} ({delta:?})",
                    pixels[i]
                );
                off_by_one += 1;
            }
        }
    }
    assert!(
        exact >= 14,
        "most masked pixels are exact (exact={exact}, off_by_one={off_by_one})"
    );
    let per_pixel: Vec<[u8; 4]> = nested_u8(get(
        &evidence,
        "lut_and_polarity.samples.job_0x68_flag7e1_b_channel_only",
    ))
    .chunks(4)
    .map(|c| [c[0], c[1], c[2], c[3]])
    .collect();
    for (i, m) in mask.iter().enumerate() {
        let exact = mask_transition_normal(
            [60, 40, 20, 255],
            [180, 200, 220, 255],
            [m[2], m[1], m[0], 255],
            128,
            64,
            256,
            true,
        )
        .unwrap();
        assert_eq!(
            [exact[2], exact[1], exact[0], exact[3]],
            per_pixel[i],
            "job 0x68 pixel {i}"
        );
    }
}
