use yu_test_support::evidence;
use yu_test_support::soft::imagefilters::apply_akarusa;
use yu_test_support::soft::imagefilters::apply_blur;
use yu_test_support::soft::imagefilters::apply_blur_h;
use yu_test_support::soft::imagefilters::apply_blur_v;
use yu_test_support::soft::imagefilters::apply_mono;
use yu_test_support::soft::imagefilters::apply_mosaic;
use yu_test_support::soft::imagefilters::apply_saido;
use yu_test_support::soft::imagefilters::apply_sepia;
use yu_test_support::soft::texture::Texture;

use crate::support::solid;

#[test]
fn tone_kernel_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;

    let sdk = evidence!("p0_tone_kernel_vectors.flat.tsv");
    let game = evidence!("p0_tone_kernel_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("p0_tone_kernel_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "5");
}

#[test]
fn saido_matches_0474_real_kernel_vectors() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::nested_u8;

    let evidence = evidence!("p0_tone_kernel_vectors.flat.tsv");
    let texture = |pixels: &[i64]| {
        let mut rgba = Vec::new();
        for px in pixels.chunks(4) {
            rgba.extend(px.iter().map(|v| *v as u8));
        }
        Texture {
            width: 2,
            height: 2,
            rgba,
        }
    };
    let sample: [[u8; 4]; 4] = [
        [0, 64, 128, 7],
        [127, 128, 255, 200],
        [10, 100, 250, 0],
        [255, 0, 1, 255],
    ];
    let mut t = Texture {
        width: 2,
        height: 2,
        rgba: sample.iter().flatten().copied().collect(),
    };
    let mut checked = 0;
    for set in 0..=256 {
        apply_saido(&mut t, set);
        let want = nested_u8(get(&evidence, &format!("saido.samples.{set}")));
        assert_eq!(t.rgba, want, "SET={set}");
        t.rgba = sample.iter().flatten().copied().collect();
        checked += 4;
    }
    for set in [0, 1, 32, 64, 127, 128, 129, 130, 192, 200, 254, 255, 256] {
        let mut t = texture(&[10, 100, 250, 7, 250, 100, 10, 7, 0, 0, 0, 255, 255, 255, 255, 255]);
        apply_saido(&mut t, set);
        let want = nested_u8(get(&evidence, &format!("saido.boundary.{set}")));
        assert_eq!(t.rgba, want, "boundary SET={set}");
        checked += 4;
    }
    for i in yu_test_support::evidence::children(&evidence, "saido.samples.random") {
        let case = format!("saido.samples.random.{i}");
        let set = yu_test_support::evidence::int(get(&evidence, &format!("{case}.set")));
        let mut t = texture(
            &nested_u8(get(&evidence, &format!("{case}.in")))
                .iter()
                .map(|v| i64::from(*v))
                .collect::<Vec<_>>(),
        );
        apply_saido(&mut t, set);
        let want = nested_u8(get(&evidence, &format!("{case}.out")));
        assert_eq!(t.rgba, want, "{case}");
        checked += 4;
    }
    assert_eq!(
        checked,
        yu_test_support::evidence::int(get(&evidence, "saido.pixels_verified")) as usize
    );
}

fn reference_saido(pixel: [u8; 4], set: i32) -> [u8; 4] {
    let mut out = pixel;
    let gray = (i32::from(pixel[0]) + i32::from(pixel[1]) + i32::from(pixel[2])) / 3;
    if set < 128 {
        for (o, &p) in out.iter_mut().zip(pixel.iter()).take(3) {
            let delta = gray - i32::from(p);
            *o = (i32::from(p) + ((delta * (128 - set)) >> 7)) as u8;
        }
    } else {
        let mut gain = set - 128;
        for &p in pixel.iter().take(3) {
            let value = i32::from(p);
            let delta = value - gray;
            let trial = value + ((delta * (set - 128)) >> 7);
            if trial > 255 && delta != 0 {
                gain = gain.min((255 - value) * 128 / delta);
            }
            if trial < 0 && delta != 0 {
                gain = gain.min(-value * 128 / delta);
            }
        }
        for c in 0..3 {
            let value = i32::from(pixel[c]);
            out[c] = (value + (((value - gray) * gain) >> 7)) as u8;
        }
    }
    out
}

#[test]
fn saido_full_set_domain_matches_independent_scalar_reference() {
    for pixel in [
        [250, 100, 10, 7],
        [0, 0, 0, 255],
        [255, 255, 255, 0],
        [255, 0, 0, 128],
        [0, 255, 0, 64],
        [0, 0, 255, 32],
        [1, 2, 3, 4],
        [254, 1, 127, 9],
    ] {
        for set in 0..=256 {
            let mut texture = solid(1, 1, pixel);
            apply_saido(&mut texture, set);
            assert_eq!(
                texture.rgba,
                reference_saido(pixel, set as i32),
                "pixel={pixel:?} set={set}"
            );
        }
    }
}

#[test]
fn saido_64_lerps_toward_plain_average() {
    let mut t = solid(1, 1, [200, 100, 0, 255]);
    apply_saido(&mut t, 64);
    assert_eq!(&t.rgba[0..3], &[150, 100, 50]);
    assert_eq!(t.rgba[3], 255, "alpha unchanged");
}

#[test]
fn saido_192_above_neutral_shrinks_k_on_overflow() {
    let mut t = solid(1, 1, [200, 100, 0, 255]);
    apply_saido(&mut t, 192);
    assert_eq!(&t.rgba[0..3], &[200, 100, 0]);
}

#[test]
fn akarusa_192_adds_64() {
    let mut t = solid(1, 1, [100, 50, 20, 255]);
    apply_akarusa(&mut t, 192);
    assert_eq!(&t.rgba[0..3], &[164, 114, 84]);
    assert_eq!(t.rgba[3], 255, "alpha unchanged");

    let mut hi = solid(1, 1, [250, 200, 10, 255]);
    apply_akarusa(&mut hi, 192);
    assert_eq!(&hi.rgba[0..3], &[255, 255, 74]);

    let mut mid = solid(1, 1, [12, 34, 56, 255]);
    apply_akarusa(&mut mid, 128);
    assert_eq!(&mid.rgba[0..3], &[12, 34, 56]);

    let mut lo = solid(1, 1, [10, 20, 30, 255]);
    apply_akarusa(&mut lo, 64);
    assert_eq!(&lo.rgba[0..3], &[0, 0, 0]);
}

#[test]
fn sepia_uses_official_bgra_weights() {
    let mut t = solid(1, 1, [200, 100, 0, 255]);
    apply_sepia(&mut t);
    assert_eq!(&t.rgba[0..3], &[136, 118, 74]);
    assert_eq!(t.rgba[3], 255, "alpha unchanged");

    let mut g = solid(1, 1, [128, 128, 128, 255]);
    apply_sepia(&mut g);
    assert_eq!(&g.rgba[0..3], &[145, 127, 83]);
}

#[test]
fn mono_threshold_splits_black_white() {
    let mut bright = solid(1, 1, [255, 255, 255, 255]);
    apply_mono(&mut bright, 160);
    assert_eq!(&bright.rgba[0..3], &[255, 255, 255]);
    let mut dim = solid(1, 1, [100, 100, 100, 255]);
    apply_mono(&mut dim, 160);
    assert_eq!(&dim.rgba[0..3], &[0, 0, 0]);
}

#[test]
fn mosaic_fills_blocks_uniformly() {
    let mut t = Texture {
        width: 4,
        height: 4,
        rgba: (0..16u8).flat_map(|i| [i * 10, 0, 0, 255]).collect(),
    };
    apply_mosaic(&mut t, 4);
    let row0: Vec<u8> = t.rgba[0..16].chunks_exact(4).map(|p| p[0]).collect();
    assert_eq!(row0, [25, 25, 45, 45]);
    assert_eq!(&t.rgba[0..4], &t.rgba[4..8]);
    assert_eq!(&t.rgba[8..12], &t.rgba[12..16]);
}

#[test]
fn blur_preserves_uniform_color() {
    let mut t = solid(8, 8, [120, 60, 30, 255]);
    apply_blur(&mut t, 8, false);
    assert!(t.rgba.chunks_exact(4).all(|p| p == [120, 60, 30, 255]));
}

#[test]
fn blur2_is_horizontal_only() {
    let mut t = Texture {
        width: 3,
        height: 3,
        rgba: vec![0; 36],
    };
    t.rgba[(3 + 1) * 4] = 90;
    t.rgba[(3 + 1) * 4 + 3] = 200;
    apply_blur_h(&mut t, 1, false);
    let px = |x: usize, y: usize| &t.rgba[(y * 3 + x) * 4..(y * 3 + x) * 4 + 4];
    assert_eq!(
        &px(0, 0)[0..3],
        &[0, 0, 0],
        "the top row does not join the horizontal pass"
    );
    assert_eq!(&px(0, 1)[0..3], &[45, 0, 0], "left: (0+90)/2");
    assert_eq!(&px(1, 1)[0..3], &[30, 0, 0], "center: 90/3");
    assert_eq!(&px(2, 1)[0..3], &[45, 0, 0], "right: (90+0)/2");
    assert_eq!(px(1, 1)[3], 200, "flag=0: alpha keeps the source value");
}

#[test]
fn blur3_is_vertical_only_and_keeps_source_alpha() {
    let mut t = Texture {
        width: 3,
        height: 3,
        rgba: vec![0; 36],
    };
    t.rgba[(3 + 1) * 4 + 1] = 90;
    t.rgba[(3 + 1) * 4 + 3] = 200;
    apply_blur_v(&mut t, 1, false);
    let px = |x: usize, y: usize| &t.rgba[(y * 3 + x) * 4..(y * 3 + x) * 4 + 4];
    assert_eq!(
        &px(0, 1)[0..3],
        &[0, 0, 0],
        "the left column does not join the vertical pass"
    );
    assert_eq!(px(1, 0)[1], 45, "top: (0+90)/2");
    assert_eq!(px(1, 1)[1], 30, "center: 90/3");
    assert_eq!(px(1, 2)[1], 45, "bottom: (90+0)/2");
    assert_eq!(px(1, 1)[3], 200, "flag=0: alpha is copied from the source image");
}

#[test]
fn blur4_is_two_pass_box() {
    let mut t = Texture {
        width: 3,
        height: 3,
        rgba: vec![0; 36],
    };
    t.rgba[(3 + 1) * 4] = 90;
    apply_blur(&mut t, 1, false);
    let r = |x: usize, y: usize| t.rgba[(y * 3 + x) * 4];

    assert_eq!(r(1, 1), 10, "center: (0+30+0)/3");
    assert_eq!(r(0, 1), 15, "left: (0+45+0)/3");
    assert_eq!(r(1, 0), 15, "top: (0+30)/2");
    assert_eq!(r(0, 0), 22, "corner: (0+45)/2");
}
