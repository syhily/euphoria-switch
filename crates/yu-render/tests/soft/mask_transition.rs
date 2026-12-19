use yu_gfx::BlendMode;
use yu_gfx::FilterMode;
use yu_render::core::Surface;
use yu_render::soft::render::*;
use yu_test_support::evidence;

#[test]
fn mask_transition_tid_ta_matches_0474_compositor_vectors() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::nested_u8;

    let evidence = evidence!("render_compositor_vectors_game.flat.tsv");
    let mask = [0u8, 0, 0, 255, 64, 64, 64, 255, 128, 128, 128, 255, 255, 255, 255, 255];
    let base = "r2_mask_transition_tid_ta";
    let mut names: Vec<String> = Vec::new();
    for (path, _) in &evidence {
        if let Some(rest) = path.strip_prefix(&format!("{base}."))
            && let Some((name, tail)) = rest.split_once('.')
            && tail == "params.flag7e"
            && !names.iter().any(|n| n == name)
        {
            names.push(name.to_string());
        }
    }
    assert_eq!(names.len(), 18);
    let mut checked = 0;
    for name in &names {
        let case = format!("{base}.{name}");
        let field = |key: &str| int(get(&evidence, &format!("{case}.params.{key}")));
        let (flag7e, sa, t, ta, la) = (
            field("flag7e") == 1,
            field("src_alpha") as u8,
            field("progress") as i16,
            field("softness") as i16,
            field("layer_a") as i16,
        );
        let want = nested_u8(get(&evidence, &format!("{case}.pixels")));
        let mut dst = Surface::new(4, 1, [20, 40, 60, 255]);
        let source = [220u8, 200, 180, sa].repeat(4);
        draw_image(
            &mut dst,
            ImageRef {
                width: 4,
                height: 1,
                rgba: &source,
            },
            DrawImageStyle {
                x: 0.0,
                y: 0.0,
                dest_width: 4.0,
                dest_height: 1.0,
                layer_a: la,
                blend: BlendMode::Normal,
                filter: FilterMode::Point,
                pixel_alpha: flag7e,
            },
            Some(TransitionMask {
                image: ImageRef {
                    width: 4,
                    height: 1,
                    rgba: &mask,
                },
                t,
                ta,
                layer_a: la,
                transform: yu_gfx::MaskTransform {
                    reverse: false,
                    flip_h: false,
                    flip_v: false,
                },
            }),
        );
        assert_eq!(dst.rgba, want, "{name}");
        checked += 4;
    }
    assert_eq!(checked, 72);
}

#[test]
fn transition_mask_channel_reads_match_the_masked_jobs() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::nested_u8;

    let evidence = evidence!("p0_transition_mask_vectors.flat.tsv");
    let cases = [
        ("t64_ta64_a256", 64, 64, 256),
        ("t128_ta0_a256", 128, 0, 256),
        ("t128_ta64_a128", 128, 64, 128),
        ("t128_ta64_a256", 128, 64, 256),
        ("t128_ta128_a256", 128, 128, 256),
        ("t128_ta256_a256", 128, 256, 256),
        ("t192_ta64_a256", 192, 64, 256),
    ];
    let mask = [(0u8, 0u8, 255u8), (64, 0, 191), (128, 0, 127), (255, 0, 0)];
    let mut exact = 0;
    for (name, t, ta, la) in cases {
        let want: Vec<[u8; 4]> = nested_u8(get(
            &evidence,
            &format!("lut_and_polarity.samples.{name}.pixels_b_0_64_128_255"),
        ))
        .chunks(4)
        .map(|c| [c[0], c[1], c[2], c[3]])
        .collect();
        for (i, (b, g, r)) in mask.iter().enumerate() {
            let mut dst = Surface::new(1, 1, [60, 40, 20, 255]);
            let source = [180u8, 200, 220, 255];
            let mask_px = [*r, *g, *b, 255];
            draw_image(
                &mut dst,
                ImageRef {
                    width: 1,
                    height: 1,
                    rgba: &source,
                },
                DrawImageStyle {
                    x: 0.0,
                    y: 0.0,
                    dest_width: 1.0,
                    dest_height: 1.0,
                    layer_a: la as i16,
                    blend: BlendMode::Normal,
                    filter: FilterMode::Point,
                    pixel_alpha: false,
                },
                Some(TransitionMask {
                    image: ImageRef {
                        width: 1,
                        height: 1,
                        rgba: &mask_px,
                    },
                    t: t as i16,
                    ta: ta as i16,
                    layer_a: la as i16,
                    transform: yu_gfx::MaskTransform {
                        reverse: false,
                        flip_h: false,
                        flip_v: false,
                    },
                }),
            );
            let got = [dst.rgba[2], dst.rgba[1], dst.rgba[0], dst.rgba[3]];
            let delta: Vec<i32> = (0..4).map(|c| i32::from(got[c]) - i32::from(want[i][c])).collect();
            if got == want[i] {
                exact += 1;
            } else {
                assert!(
                    delta[..3].iter().all(|d| d.abs() <= 1),
                    "{name} mask b={b}: {got:?} vs {:?} ({delta:?})",
                    want[i]
                );
            }
        }
    }
    assert!(exact >= 14, "most masked pixels are exact (exact={exact})");
}

#[test]
fn mask_kernel_notes_match_0474_compositor_vectors() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::nested_u8;

    let evidence = evidence!("render_compositor_vectors_game.flat.tsv");
    let base = "r2_mask_kernel_notes";
    let mut names: Vec<String> = Vec::new();
    for (path, _) in &evidence {
        if let Some(rest) = path.strip_prefix(&format!("{base}."))
            && let Some((name, tail)) = rest.split_once('.')
            && tail == "params.flag7e"
            && !names.iter().any(|n| n == name)
        {
            names.push(name.to_string());
        }
    }
    assert_eq!(names.len(), 5);
    let bgra = |p: [u8; 4]| [p[2], p[1], p[0], p[3]];
    let gradient = [
        [0u8, 0, 255, 255],
        [64, 0, 191, 255],
        [128, 0, 127, 255],
        [255, 0, 0, 255],
    ]
    .iter()
    .flat_map(|p| bgra(*p))
    .collect::<Vec<u8>>();
    let flat = [
        [0u8, 0, 0, 255],
        [64, 64, 64, 255],
        [128, 128, 128, 255],
        [255, 255, 255, 255],
    ]
    .iter()
    .flatten()
    .copied()
    .collect::<Vec<u8>>();
    for name in &names {
        let case = format!("{base}.{name}");
        let field = |key: &str| int(get(&evidence, &format!("{case}.params.{key}")));
        let (flag7e, sa, t, ta, la) = (
            field("flag7e") == 1,
            field("src_alpha") as u8,
            field("progress") as i16,
            field("softness") as i16,
            field("layer_a") as i16,
        );
        let dst_px = bgra(
            nested_u8(get(&evidence, &format!("{case}.params.dst")))[..4]
                .try_into()
                .unwrap(),
        );
        let want = nested_u8(get(&evidence, &format!("{case}.pixels")));
        let mask: &[u8] = if name.contains("gradient") { &gradient } else { &flat };
        let mut dst = Surface::new(4, 1, dst_px);
        let source = [180u8, 200, 220, sa].repeat(4);
        draw_image(
            &mut dst,
            ImageRef {
                width: 4,
                height: 1,
                rgba: &source,
            },
            DrawImageStyle {
                x: 0.0,
                y: 0.0,
                dest_width: 4.0,
                dest_height: 1.0,
                layer_a: la,
                blend: BlendMode::Normal,
                filter: FilterMode::Point,
                pixel_alpha: flag7e,
            },
            Some(TransitionMask {
                image: ImageRef {
                    width: 4,
                    height: 1,
                    rgba: mask,
                },
                t,
                ta,
                layer_a: la,
                transform: yu_gfx::MaskTransform {
                    reverse: false,
                    flip_h: false,
                    flip_v: false,
                },
            }),
        );
        let got: Vec<u8> = dst
            .rgba
            .chunks_exact(4)
            .flat_map(|p| bgra(p.try_into().unwrap()))
            .collect();
        assert_eq!(got, want, "{name}");
    }
}
