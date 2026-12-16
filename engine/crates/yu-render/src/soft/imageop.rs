use yu_gfx::ImageAction;

use crate::soft::texture::Texture;

pub fn apply_rect_paint(
    texture: &mut Texture,
    action: ImageAction,
    set: i64,
    region: Option<(i64, i64, i64, i64)>,
) -> Result<(), &'static str> {
    let paint = yu_gfx::surface::Paint::new(&action, set).ok_or("gfx.imageop.not_rectpaint")?;
    paint.apply(texture, region);
    Ok(())
}

pub fn apply_reverse(texture: &mut Texture) {
    yu_gfx::surface::PixelTransform::Reverse.apply(texture);
}

pub fn apply_horizontal(texture: &mut Texture) {
    yu_gfx::surface::PixelTransform::Horizontal.apply(texture);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tex(w: u32, h: u32, px: [u8; 4]) -> Texture {
        Texture {
            width: w,
            height: h,
            rgba: px
                .iter()
                .copied()
                .cycle()
                .take((w * h * 4) as usize)
                .collect(),
        }
    }

    #[test]
    fn rectpaint_sets_rgb_and_forces_opaque_alpha() {
        let mut t = tex(1, 1, [10, 20, 30, 0]);
        apply_rect_paint(&mut t, ImageAction::RectPaint, 0x00112233, None).unwrap();

        assert_eq!(t.pixel(0, 0), Some([0x11, 0x22, 0x33, 0xff]));
    }

    #[test]
    fn rectpaint2_changes_only_alpha() {
        let mut t = tex(1, 1, [10, 20, 30, 255]);
        apply_rect_paint(&mut t, ImageAction::RectPaint2, 0x80, None).unwrap();
        assert_eq!(t.pixel(0, 0), Some([10, 20, 30, 0x80]));
    }

    #[test]
    fn rectpaint3_writes_argb() {
        let mut t = tex(1, 1, [0, 0, 0, 0]);
        apply_rect_paint(&mut t, ImageAction::RectPaint3, 0x8040c020, None).unwrap();
        assert_eq!(t.pixel(0, 0), Some([0x40, 0xc0, 0x20, 0x80]));
    }

    #[test]
    fn rectpaint_region_is_inclusive_and_clipped() {
        let mut t = tex(4, 4, [0, 0, 0, 255]);
        apply_rect_paint(
            &mut t,
            ImageAction::RectPaint3,
            0xff00ff00,
            Some((1, 1, 2, 2)),
        )
        .unwrap();
        assert_eq!(t.pixel(0, 0), Some([0, 0, 0, 255]));
        assert_eq!(t.pixel(1, 1), Some([0, 255, 0, 255]));
        assert_eq!(t.pixel(2, 2), Some([0, 255, 0, 255]));
        assert_eq!(t.pixel(3, 3), Some([0, 0, 0, 255]));

        let mut t = tex(2, 2, [0, 0, 0, 255]);
        apply_rect_paint(
            &mut t,
            ImageAction::RectPaint3,
            0xffff0000,
            Some((-5, -5, 99, 99)),
        )
        .unwrap();
        assert_eq!(t.pixel(0, 0), Some([255, 0, 0, 255]));
        assert_eq!(t.pixel(1, 1), Some([255, 0, 0, 255]));
    }

    /// `reverse/evidence/render_boundary_vectors.json` (real CG / CGACT handlers): RESIZE keeps
    /// the §7.7b canvas rule (128,128,128,0 fill, the source copied at (X,Y), cropped to the new
    /// size), SIZE2 degenerate sizes, RECTPAINT region clipping (a reversed region writes
    /// nothing) and the 2x3 rotation cases. Evidence pixels are engine memory order
    /// (B, G, R, A); the port stores (R, G, B, A). The source ramp is `(i, 10+i, 20+i, 200+i)`.
    #[test]
    fn boundary_vectors_match_the_handlers() {
        use crate::test_evidence::{get, ints, nested_u8, rows};
        let evidence = rows(include_str!(
            "../../../../../reverse/evidence/render_boundary_vectors.flat.tsv"
        ));
        let pixels = |rgba: &[u8]| -> Vec<[u8; 4]> {
            rgba.chunks_exact(4)
                .map(|c| [c[0], c[1], c[2], c[3]])
                .collect()
        };
        let expected = |path: &str| -> Vec<[u8; 4]> {
            nested_u8(get(&evidence, path))
                .chunks(4)
                .map(|c| [c[2], c[1], c[0], c[3]])
                .collect()
        };
        let ramp = |w: usize, h: usize| -> Texture {
            Texture {
                width: w as u32,
                height: h as u32,
                rgba: (0..w * h)
                    .flat_map(|i| [20 + i as u8, 10 + i as u8, i as u8, 200 + i as u8])
                    .collect(),
            }
        };
        for key in [
            "resize_-1_-1_-1_-1",
            "resize_-1_0_-1_0",
            "resize_1_-1_1_-1",
            "resize_2_-2_0_0",
        ] {
            let d = ints(get(&evidence, &format!("{key}.deltas")));
            let mut t = ramp(3, 3);
            apply_resize(&mut t, d[0], d[2], d[1], d[3]).unwrap();
            assert_eq!(
                (u64::from(t.width), u64::from(t.height)),
                (
                    get(&evidence, &format!("{key}.state.w")).parse().unwrap(),
                    get(&evidence, &format!("{key}.state.h")).parse().unwrap()
                ),
                "{key}"
            );
            assert_eq!(
                pixels(&t.rgba),
                expected(&format!("{key}.state.pixels")),
                "{key}"
            );
        }
        for (key, sw, sh, dw, dh) in [
            ("size2_1x1_to_2x2", 1, 1, 2, 2),
            ("size2_2x2_to_1x1", 2, 2, 1, 1),
            ("size2_2x2_to_2x2", 2, 2, 2, 2),
            ("size2_1x1_to_1x1", 1, 1, 1, 1),
        ] {
            let src = ramp(sw, sh);
            let out = yu_gfx::surface::scale::bilinear(
                &src,
                yu_gfx::SizeU32 {
                    width: dw,
                    height: dh,
                },
                [0, 0, sw as i64 - 1, sh as i64 - 1],
                yu_gfx::surface::scale::ScaleProfile::Modern,
            );
            assert_eq!(out.len(), dw as usize * dh as usize * 4, "{key}");
            assert_eq!(
                pixels(&out),
                expected(&format!("{key}.state.pixels")),
                "{key}"
            );
        }
        for (key, action) in [
            ("rectpaint52_2_2_9_9_set020304", ImageAction::RectPaint),
            ("rectpaint52_-1_-1_2_2_set020304", ImageAction::RectPaint),
            ("rectpaint53_2_2_9_9_set000080", ImageAction::RectPaint2),
            ("rectpaint53_2_2_1_1_set000080", ImageAction::RectPaint2),
            ("rectpaint54_-1_-1_2_2_set020304", ImageAction::RectPaint3),
            ("rectpaint53_0_0_3_3_set0000ff", ImageAction::RectPaint2),
        ] {
            let fields: Vec<&str> = key.split('_').collect();
            let region: Vec<i64> = fields[1..5].iter().map(|v| v.parse().unwrap()).collect();
            let set = i64::from_str_radix(fields[5].trim_start_matches("set"), 16).unwrap();
            let mut t = ramp(4, 4);
            let before = t.rgba.clone();
            apply_rect_paint(
                &mut t,
                action,
                set,
                Some((region[0], region[1], region[2], region[3])),
            )
            .unwrap();
            let changed: Vec<i64> = t
                .rgba
                .chunks_exact(4)
                .zip(before.chunks_exact(4))
                .enumerate()
                .filter(|(_, (a, b))| a != b)
                .map(|(i, _)| i as i64)
                .collect();
            assert_eq!(
                changed,
                ints(get(&evidence, &format!("{key}.changed"))),
                "{key}"
            );
        }
        for (key, angle) in [
            ("rotation_90_non_square", 90),
            ("rotation_180_non_square", 180),
            ("rotation_270_non_square", 270),
        ] {
            let src = ramp(2, 3);
            let out = yu_gfx::surface::rotation::apply_new(&src, angle);
            assert_eq!(
                (out.width, out.height),
                (2, 3),
                "{key}: the canvas size is kept"
            );
            assert_eq!(
                pixels(&out.rgba),
                expected(&format!("{key}.state.pixels")),
                "{key}"
            );
        }
    }

    /// `reverse/evidence/cgact_matrix_vectors.json` — the command-level matrix of §7.3b
    /// (real CGACT handler, kernels on real pixels): RESIZE with (X, X2, Y, Y2) deltas, SIZE2
    /// self / ID→ID2, ROTATION 90 on 3x3, MEIDO 0x80808080 identity, SAIDO 32, AKARUSA 200,
    /// REVERSE, and the TRANSITION factor branches (SET 63 → 63, 127 → pavgb 128, 200 → 200)
    /// including the ID→ID2→ID3 target blend. Pixels are engine BGRA; the port is RGBA.
    #[test]
    fn cgact_matrix_vectors_match_the_handler() {
        use crate::soft::imagefilters::{apply_akarusa, apply_saido};
        use crate::test_evidence::{get, int, nested_u8, rows};
        let evidence = rows(include_str!(
            "../../../../../reverse/evidence/cgact_matrix_vectors.flat.tsv"
        ));
        let pixels = |rgba: &[u8]| -> Vec<[u8; 4]> {
            rgba.chunks_exact(4)
                .map(|c| [c[0], c[1], c[2], c[3]])
                .collect()
        };
        let expected = |path: &str| -> Vec<[u8; 4]> {
            nested_u8(get(&evidence, path))
                .chunks(4)
                .map(|c| [c[2], c[1], c[0], c[3]])
                .collect()
        };
        let to_rgba = |bgra: &[[u8; 4]]| -> Vec<u8> {
            bgra.iter()
                .flat_map(|px| [px[2], px[1], px[0], px[3]])
                .collect()
        };
        let ramp = |w: usize, h: usize| -> Texture {
            Texture {
                width: w as u32,
                height: h as u32,
                rgba: (0..w * h)
                    .flat_map(|i| [20 + i as u8, 10 + i as u8, i as u8, 200 + i as u8])
                    .collect(),
            }
        };

        for (key, deltas) in [
            ("resize_expand_all_sides", [1, 1, 1, 1]),
            ("resize_left_crop_shift", [-1, 1, 0, 0]),
            ("resize_top_crop_shift", [0, 0, -1, 1]),
            ("resize_right_crop_bottom_expand", [0, -1, 0, 1]),
            ("resize_diagonal_shift", [-1, 1, -1, 1]),
        ] {
            let mut t = if key == "resize_expand_all_sides" {
                Texture {
                    width: 2,
                    height: 2,
                    rgba: vec![1, 1, 1, 255, 2, 2, 2, 255, 3, 3, 3, 255, 4, 4, 4, 255],
                }
            } else {
                ramp(4, 4)
            };
            apply_resize(&mut t, deltas[0], deltas[2], deltas[1], deltas[3]).unwrap();
            assert_eq!(
                (u64::from(t.width), u64::from(t.height)),
                (
                    get(&evidence, &format!("{key}.state.w")).parse().unwrap(),
                    get(&evidence, &format!("{key}.state.h")).parse().unwrap()
                ),
                "{key}"
            );
            assert_eq!(
                pixels(&t.rgba),
                expected(&format!("{key}.state.pixels")),
                "{key}"
            );
        }

        // The dispatcher (`0x430bc5`) selects the threaded kernel only when
        // `[0x5b34ec] != 0 && [0x59604c] != 0`; this harness leaves `0x5b34ec` at 0 after the
        // startup call, so its SIZE2 pixels come from the direct kernel (the legacy profile).
        let size2 = |key: &str, src: &Texture, dw: u32, dh: u32, path: &str| {
            let out = yu_gfx::surface::scale::bilinear(
                src,
                yu_gfx::SizeU32 {
                    width: dw,
                    height: dh,
                },
                [0, 0, i64::from(src.width) - 1, i64::from(src.height) - 1],
                yu_gfx::surface::scale::ScaleProfile::Legacy,
            );
            assert_eq!(pixels(&out), expected(path), "{key}");
        };
        size2(
            "size2_self",
            &Texture {
                width: 2,
                height: 2,
                rgba: vec![1, 1, 1, 255, 2, 2, 2, 255, 3, 3, 3, 255, 4, 4, 4, 255],
            },
            4,
            4,
            "size2_self.state.pixels",
        );
        size2(
            "size2_remalloc_reuse",
            &ramp(4, 4),
            2,
            2,
            "size2_remalloc_reuse.B.pixels",
        );

        let src = Texture {
            width: 3,
            height: 3,
            rgba: to_rgba(&[
                [1, 11, 21, 31],
                [2, 12, 22, 32],
                [3, 13, 23, 33],
                [4, 14, 24, 34],
                [5, 15, 25, 35],
                [6, 16, 26, 36],
                [7, 17, 27, 37],
                [8, 18, 28, 38],
                [9, 19, 29, 39],
            ]),
        };
        let out = yu_gfx::surface::rotation::apply_new(&src, 90);
        assert_eq!((out.width, out.height), (3, 3));
        assert_eq!(pixels(&out.rgba), expected("rotation_90.state.pixels"));

        let tone = [10u8, 100, 250, 7];
        let mut t = Texture {
            width: 2,
            height: 2,
            rgba: to_rgba(&[tone; 4]),
        };
        apply_meido(&mut t, 0x0080_8080);
        assert_eq!(pixels(&t.rgba), expected("meido_neutral.state.pixels"));
        let mut t = Texture {
            width: 2,
            height: 2,
            rgba: to_rgba(&[tone; 4]),
        };
        apply_saido(&mut t, 32);
        assert_eq!(pixels(&t.rgba), expected("saido_32.state.pixels"));
        let mut t = Texture {
            width: 2,
            height: 2,
            rgba: to_rgba(&[tone; 4]),
        };
        apply_akarusa(&mut t, 200);
        assert_eq!(pixels(&t.rgba), expected("akarusa_200.state.pixels"));
        let mut t = Texture {
            width: 2,
            height: 2,
            rgba: to_rgba(&[tone; 4]),
        };
        apply_reverse(&mut t);
        assert_eq!(pixels(&t.rgba), expected("reverse.state.pixels"));

        let black = [0u8, 0, 0, 255];
        let white = [255u8, 255, 255, 255];
        for set in [63, 127, 200] {
            let out = blend_transition(
                &Texture {
                    width: 2,
                    height: 2,
                    rgba: black.repeat(4),
                },
                &Texture {
                    width: 2,
                    height: 2,
                    rgba: white.repeat(4),
                },
                set,
                Some((2, 2)),
            );
            assert_eq!(
                i64::from(out.rgba[0]),
                int(get(
                    &evidence,
                    &format!("transition_factor_branches.set_to_output.{set}")
                )),
                "SET={set}"
            );
        }
        let out = blend_transition(
            &Texture {
                width: 2,
                height: 2,
                rgba: to_rgba(&[[0, 0, 255, 255]; 4]),
            },
            &Texture {
                width: 2,
                height: 2,
                rgba: to_rgba(&[[255, 0, 0, 255]; 4]),
            },
            127,
            Some((2, 2)),
        );
        assert_eq!(
            pixels(&out.rgba),
            expected("transition_id_id2_target.target.pixels")
        );
        assert_eq!(
            get(&evidence, "transition_missing_target_faults.fault").trim_matches('"'),
            "Invalid memory read (UC_ERR_READ_UNMAPPED)",
            "ID3 must already exist"
        );
    }

    /// `cgact_matrix_vectors_game.json` against the SDK run: the whole §7.3b matrix (COPY2
    /// crops / reversed regions / source rewrites / FILE rebinds, RESIZE crops and shifts, SIZE2
    /// self / ID2 / same-size reuse / REMALLOC reuse, the gated SIZE/SIZE4 allocations,
    /// MERGE/MERGE2, RECTPAINT variants, TRANSITION branches, ROTATION, tone ops, priority, and
    /// the five TEXT/BNO cases) is identical on the game build. The 2014 image struct reads
    /// w/h/flag at +8, the buffer pointer and the +0x99 reuse flag where the 0.474 one does.
    #[test]
    fn cgact_matrix_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../../reverse/evidence/cgact_matrix_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../../reverse/evidence/cgact_matrix_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        let mut compared = 0;
        for (path, value) in &sdk {
            compared += 1;
            assert_eq!(get(&game, path), value, "{path}");
        }
        assert!(compared > 250, "{compared}");
        let diff = rows(include_str!(
            "../../../../../reverse/evidence/cgact_matrix_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "41");
        assert_eq!(get(&diff, "compared_cases"), "41");
        let check = rows(include_str!(
            "../../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        assert_eq!(
            get(&diff, "twins.cg_handler"),
            get(&check, "handlers.1.game")
        );
        assert_eq!(get(&diff, "twins.size"), get(&check, "code.size.generated"));
    }

    /// `reachability_vectors_game.json` against the SDK run: the SAIDO (32 / 128 / 200) and
    /// ROTATION (0 / 45 / 90 / 180 / 270 / 360) kernel outputs are identical on the game build
    /// (SAIDO `0x42fce8 -> 0x42f7b8`, rotation `0x434a64 -> 0x434544`).
    #[test]
    fn reachability_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../../reverse/evidence/reachability_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../../reverse/evidence/reachability_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../../reverse/evidence/reachability_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "10");
    }

    /// SAIDO 32 / 128 / 200 — 128 is the identity — and ROTATION 0 / 360 / 180 / 45 / 90 / 270
    /// on a 2x2 canvas (the defined-region gaps of 90 / 270 keep the 0xCC prefill, the rest
    /// zero). Pixels are engine BGRA; the port is RGBA.
    #[test]
    fn reachability_vectors_match_the_kernels() {
        use crate::soft::imagefilters::apply_saido;
        use crate::test_evidence::{get, nested_u8, rows};
        let evidence = rows(include_str!(
            "../../../../../reverse/evidence/reachability_vectors.flat.tsv"
        ));
        let to_rgba = |bgra: &[u8]| -> Vec<u8> {
            bgra.chunks_exact(4)
                .flat_map(|px| [px[2], px[1], px[0], px[3]])
                .collect()
        };
        let source = nested_u8(get(&evidence, "saido_kernel_32.input"));
        for set in [32, 128, 200] {
            assert_eq!(
                nested_u8(get(&evidence, &format!("saido_kernel_{set}.input"))),
                source
            );
            let mut t = Texture {
                width: 2,
                height: 2,
                rgba: to_rgba(&source),
            };
            apply_saido(&mut t, set);
            assert_eq!(
                t.rgba,
                to_rgba(&nested_u8(get(
                    &evidence,
                    &format!("saido_kernel_{set}.output")
                ))),
                "SAIDO {set}"
            );
            assert_eq!(
                get(&evidence, &format!("saido_kernel_{set}.matches_reference")),
                "true"
            );
        }
        for (angle, key) in [
            (0, "0"),
            (360, "360"),
            (180, "180"),
            (45, "45"),
            (90, "90"),
            (270, "270"),
        ] {
            let src = Texture {
                width: 2,
                height: 2,
                rgba: to_rgba(&source),
            };
            let out = yu_gfx::surface::rotation::apply_new(&src, angle);
            assert_eq!(
                out.rgba,
                to_rgba(&nested_u8(get(
                    &evidence,
                    &format!("rotation_kernel_{key}.pixels")
                ))),
                "ROTATION {angle}"
            );
            if angle == 0 || angle == 360 {
                assert_eq!(
                    get(&evidence, &format!("rotation_kernel_{key}.equals_source")),
                    "true"
                );
            }
        }
        let list = |path: &str| -> Vec<i64> {
            get(&evidence, path)
                .trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split(',')
                .map(|v| v.trim().parse().unwrap())
                .collect()
        };
        assert_eq!(list("summary.saido_distinct_sets"), vec![32, 128, 200]);
        assert_eq!(list("summary.rotation_identity_angles"), vec![0, 360]);
        assert_eq!(list("summary.rotation_reverse_angles"), vec![180]);
    }
}

#[cfg(test)]
mod scale_tests {
    use crate::core::scale_region;
    use crate::soft::texture::Texture;

    #[test]
    fn nearest_maps_with_integer_division() {
        let src = Texture {
            width: 2,
            height: 2,
            rgba: vec![1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255],
        };
        let out = scale_region(&src, 4, 4, None, false);
        assert_eq!(out.width, 4);

        assert_eq!(&out.rgba[0..4], &[1, 2, 3, 255]);
        assert_eq!(&out.rgba[8..12], &[4, 5, 6, 255]);

        assert_eq!(&out.rgba[32..36], &[7, 8, 9, 255]);
    }

    #[test]
    fn region_is_inclusive() {
        let src = Texture {
            width: 4,
            height: 1,
            rgba: vec![1, 0, 0, 255, 2, 0, 0, 255, 3, 0, 0, 255, 4, 0, 0, 255],
        };
        let out = scale_region(&src, 3, 1, Some((1, 0, 2, 0)), false);
        assert_eq!(&out.rgba[0..4], &[2, 0, 0, 255]);
        assert_eq!(&out.rgba[8..12], &[3, 0, 0, 255]);
    }
}

pub fn apply_resize(
    texture: &mut Texture,
    x: i64,
    y: i64,
    x2: i64,
    y2: i64,
) -> Result<(), &'static str> {
    let new_w = i64::from(texture.width) + x + x2;
    let new_h = i64::from(texture.height) + y + y2;

    if new_w < 1 || new_h < 1 {
        return Err("gfx.imageop.resize.invalid");
    }
    let (new_w, new_h) = (new_w as u32, new_h as u32);
    if new_w > 0x2000 {
        return Err("gfx.imageop.resize.too_large");
    }
    // The engine fills the canvas with DAT_00596738 = 0x00808080 before copying (RE-EUPHORIA.md §7.7b).
    let mut out = vec![0u8; (new_w as usize) * (new_h as usize) * 4];
    for px in out.chunks_exact_mut(4) {
        px.copy_from_slice(&[128, 128, 128, 0]);
    }

    for sy in 0..texture.height as i64 {
        let dy = sy + y;
        if dy < 0 || dy >= i64::from(new_h) {
            continue;
        }
        for sx in 0..texture.width as i64 {
            let dx = sx + x;
            if dx < 0 || dx >= i64::from(new_w) {
                continue;
            }
            let si = ((sy as usize) * (texture.width as usize) + sx as usize) * 4;
            let di = ((dy as usize) * (new_w as usize) + dx as usize) * 4;
            out[di..di + 4].copy_from_slice(&texture.rgba[si..si + 4]);
        }
    }
    texture.width = new_w;
    texture.height = new_h;
    texture.rgba = out;
    Ok(())
}

pub fn apply_trim(texture: &mut Texture, mask: i64) {
    let (w, h) = (texture.width, texture.height);
    if w == 0 || h == 0 {
        return;
    }
    let row_clear = |tex: &Texture, y: u32| -> bool {
        let row = (y as usize) * (tex.width as usize) * 4;
        (0..tex.width as usize).all(|x| tex.rgba[row + x * 4 + 3] == 0)
    };
    let col_clear = |tex: &Texture, x: u32| -> bool {
        (0..tex.height as usize)
            .all(|y| tex.rgba[(y * (tex.width as usize) + x as usize) * 4 + 3] == 0)
    };
    let mut top = 0u32;
    let mut bottom = 0u32;
    let mut left = 0u32;
    let mut right = 0u32;
    if mask & 8 != 0 {
        while top < h && row_clear(texture, top) {
            top += 1;
        }
    }
    if mask & 4 != 0 {
        while bottom < h - top && row_clear(texture, h - 1 - bottom) {
            bottom += 1;
        }
    }
    if mask & 2 != 0 {
        while left < w && col_clear(texture, left) {
            left += 1;
        }
    }
    if mask & 1 != 0 {
        while right < w - left && col_clear(texture, w - 1 - right) {
            right += 1;
        }
    }
    let new_w = w.saturating_sub(left + right);
    let new_h = h.saturating_sub(top + bottom);
    if new_w == 0 || new_h == 0 {
        return;
    }
    let mut out = vec![0u8; (new_w as usize) * (new_h as usize) * 4];
    for y in 0..new_h as usize {
        for x in 0..new_w as usize {
            let si = ((y + top as usize) * (w as usize) + (x + left as usize)) * 4;
            let di = (y * (new_w as usize) + x) * 4;
            out[di..di + 4].copy_from_slice(&texture.rgba[si..si + 4]);
        }
    }
    texture.width = new_w;
    texture.height = new_h;
    texture.rgba = out;
}

pub use yu_gfx::surface::glyph::apply_meido;

fn row_span_rgba(row: &[u8], width: usize) -> (usize, usize) {
    let mut first = usize::MAX;
    let mut last = 0usize;
    for (x, px) in row.chunks_exact(4).take(width).enumerate() {
        if px != [0, 0, 0, 0] {
            if first == usize::MAX {
                first = x;
            }
            last = x;
        }
    }
    (first, last)
}

pub use yu_gfx::surface::merge::alpha_span;

#[inline]
/// One pixel of the CGACT TRANSITION kernel `0x402a48` (`w = T + 1`; `reverse/evidence/
/// cpu_blend_transition.tsv`). The MMX pair loop has three branches: `w < 128` uses
/// `a + ((b - a) * w >> 8)`, `w == 128` is `pavgb` (`(a + b + 1) >> 1`), `w > 128` swaps the
/// roles with `256 - w`; the scalar tail pixel of an odd-width row call always uses the first
/// form (`sarl`, floor), so `T = 127` on a 1- or 3-wide target gives `127`, not `128`.
pub(crate) fn transition_pixel(
    from: [u8; 4],
    to: [u8; 4],
    weight: u32,
    scalar_tail: bool,
) -> [u8; 4] {
    let mut out = [0u8; 4];
    for (c, out) in out.iter_mut().enumerate() {
        let a = i32::from(from[c]);
        let b = i32::from(to[c]);
        let value = if scalar_tail || weight < 128 {
            a + (((b - a) * weight as i32) >> 8)
        } else if weight == 128 {
            (a + b + 1) >> 1
        } else {
            b + (((a - b) * (256 - weight) as i32) >> 8)
        };
        *out = value.clamp(0, 255) as u8;
    }
    out
}

/// `size` is the output layer's canvas: the engine runs the kernel over the target's rows
/// (`count = target_width * 4`), so the pair/tail geometry follows the target, not the sources.
pub fn blend_transition(
    from: &Texture,
    to: &Texture,
    blend: i64,
    size: Option<(u32, u32)>,
) -> Texture {
    let f = (blend.clamp(0, 255) as u32) + 1;
    let (w, h) = size.unwrap_or((to.width, to.height));
    if w == 0 || h == 0 {
        return Texture {
            width: w,
            height: h,
            rgba: Vec::new(),
        };
    }
    let ww = w as usize;
    let mut out = vec![0u8; ww * (h as usize) * 4];
    let fw = from.width as usize;
    let fh = from.height as usize;
    let overlap = fw.min(ww);
    for y in 0..h as usize {
        let Some(to_row) = to.rgba.get(y * ww * 4..(y + 1) * ww * 4) else {
            break;
        };
        let from_row = if y < fh {
            from.rgba.get(y * fw * 4..y * fw * 4 + overlap * 4)
        } else {
            None
        };
        let (mut x0, mut x1) = row_span_rgba(to_row, ww);
        if let Some(from_row) = from_row {
            let (fx0, fx1) = row_span_rgba(from_row, overlap);
            x0 = x0.min(fx0);
            x1 = x1.max(fx1);
        }
        if x0 > x1 {
            continue;
        }
        let x1 = x1.min(ww - 1);
        let out_row = &mut out[y * ww * 4 + x0 * 4..y * ww * 4 + (x1 + 1) * 4];
        let to_span = &to_row[x0 * 4..(x1 + 1) * 4];

        let from_span: Option<&[u8]> = from_row.and_then(|row| {
            let start = (x0 * 4).min(row.len());
            let end = ((x1 + 1) * 4).min(row.len());
            (start < end).then(|| &row[start..end])
        });
        // The engine runs the kernel over the whole row (count = width * 4): the last pixel of an
        // odd-width row is the scalar tail.
        let scalar_tail_x = (ww % 2 == 1).then_some(ww - 1);
        for (i, dst) in out_row.chunks_exact_mut(4).enumerate() {
            let base = i * 4;

            let mut px_to = [0u8; 4];
            let mut px_from = [0u8; 4];
            for c in 0..4 {
                if base + c < to_span.len() {
                    px_to[c] = to_span[base + c];
                }
                px_from[c] = match from_span {
                    Some(span) if base + c < span.len() => span[base + c],
                    _ => 0,
                };
            }
            let scalar_tail = scalar_tail_x == Some(x0 + i);
            dst.copy_from_slice(&transition_pixel(px_from, px_to, f, scalar_tail));
        }
    }
    Texture {
        width: w,
        height: h,
        rgba: out,
    }
}

pub fn transition_into(
    base: Texture,
    from: &Texture,
    to: &Texture,
    dx: i64,
    dy: i64,
    blend: i64,
) -> Texture {
    let dx = dx.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    let dy = dy.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    let mut out = base;
    let (x_start, y_start, x_end, y_end, ux0, _uy0) = transition_rect(&out, from, dx, dy);
    if x_start >= x_end || y_start >= y_end {
        return out;
    }
    let k = (blend.clamp(0, 255) as u32) + 1;
    let (tw, th) = (to.width as i64, to.height as i64);
    let out_stride = out.width as usize * 4;
    let from_stride = from.width as usize * 4;
    let to_stride = to.width as usize * 4;
    for ty in y_start..y_end {
        let sy = (ty - dy) as usize;
        let fx0 = ux0;
        let from_row = &from.rgba[sy * from_stride + fx0 * 4..][..(x_end - x_start) as usize * 4];
        for i in 0..(x_end - x_start) as usize {
            let sx = fx0 as i64 + i as i64;
            let mut px_to = [0u8; 4];
            if sx < tw && (sy as i64) < th {
                let ti = sy * to_stride + (sx as usize) * 4;
                px_to.copy_from_slice(&to.rgba[ti..ti + 4]);
            }
            let fi = i * 4;
            let mut px_from = [0u8; 4];
            px_from.copy_from_slice(&from_row[fi..fi + 4]);
            let rect_width = (x_end - x_start) as usize;
            let scalar_tail = rect_width % 2 == 1 && i == rect_width - 1;
            let px = transition_pixel(px_from, px_to, k, scalar_tail);
            let di = (ty as usize) * out_stride + ((x_start as usize) + i) * 4;
            out.rgba[di..di + 4].copy_from_slice(&px);
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub fn transition2_into(
    base: Texture,
    from: &Texture,
    to: &Texture,
    mask: &Texture,
    dx: i64,
    dy: i64,
    set: i64,
    set2: i64,
) -> Texture {
    let dx = dx.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    let dy = dy.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    let mut out = base;
    let (x_start, y_start, x_end, y_end, ux0, _uy0) = transition_rect(&out, from, dx, dy);
    if x_start >= x_end || y_start >= y_end {
        return out;
    }
    // 0x43649a: f = 256 - min(SET, 255) in 32 bits; f == 256 copies A, f <= 1 copies B, and a
    // negative SET runs the builder with f > 256.
    let f = 256i32.wrapping_sub((set as i32).min(255));
    let copy_from = f == 256;
    let copy_to = f <= 1;
    let table = if copy_from || copy_to {
        [0i32; 256]
    } else {
        transition2_weight_table(f, set2 as i32)
    };
    let out_stride = out.width as usize * 4;
    let from_stride = from.width as usize * 4;
    let to_stride = to.width as usize * 4;
    let mask_stride = mask.width as usize * 4;
    for ty in y_start..y_end {
        let sy = (ty - dy) as usize;
        let w = (x_end - x_start) as usize;
        let frow = &from.rgba[sy * from_stride + ux0 * 4..][..w * 4];

        let trow = if sy < to.height as usize && ux0 < to.width as usize {
            let start = sy * to_stride + ux0 * 4;
            let avail = (to.width as usize - ux0) * 4;
            Some(&to.rgba[start..start + avail.min(w * 4)])
        } else {
            None
        };
        let mrow = if sy < mask.height as usize && ux0 < mask.width as usize {
            let start = sy * mask_stride + ux0 * 4;
            let avail = (mask.width as usize - ux0) * 4;
            Some(&mask.rgba[start..start + avail.min(w * 4)])
        } else {
            None
        };
        for i in 0..w {
            let fi = i * 4;
            let mut px_a = [0u8; 4];
            px_a.copy_from_slice(&frow[fi..fi + 4]);
            let mut px_b = [0u8; 4];
            if let Some(row) = trow {
                if fi + 4 <= row.len() {
                    px_b.copy_from_slice(&row[fi..fi + 4]);
                }
            }
            let px = if copy_from {
                px_a
            } else if copy_to {
                px_b
            } else {
                let mb = mrow
                    .and_then(|row| (fi + 4 <= row.len()).then(|| row[fi + 2]))
                    .unwrap_or(0);
                transition2_pixel(px_a, px_b, table[mb as usize])
            };
            let di = (ty as usize) * out_stride + ((x_start as usize) + i) * 4;
            out.rgba[di..di + 4].copy_from_slice(&px);
        }
    }
    out
}

fn transition_rect(
    base: &Texture,
    from: &Texture,
    dx: i64,
    dy: i64,
) -> (i64, i64, i64, i64, usize, usize) {
    let x_start = dx.max(0);
    let y_start = dy.max(0);
    let x_end = dx
        .saturating_add(i64::from(from.width))
        .min(i64::from(base.width));
    let y_end = dy
        .saturating_add(i64::from(from.height))
        .min(i64::from(base.height));
    let ux0 = (x_start - dx) as usize;
    let uy0 = (y_start - dy) as usize;
    (
        x_start,
        y_start,
        x_end.max(x_start),
        y_end.max(y_start),
        ux0,
        uy0,
    )
}

/// The LUT builder `0x436860` (`eax` = f, `edx` = SET2): `SET2 == 256` is a hard threshold at
/// the mask byte SET (`T[i] = 0` below it, `256` from it); otherwise every entry is
/// `(i*SET2)/2 + (SET2/2)*f + f - 128*SET2` clamped at 255 only, plus one, in 32-bit arithmetic
/// (a negative entry stays negative; the pixel loop copies B for every weight <= 1).
fn transition2_weight_table(f: i32, set2: i32) -> [i32; 256] {
    let mut table = [0i32; 256];
    if set2 == 256 {
        let set = 256i32.wrapping_sub(f);
        for (j, w) in table.iter_mut().enumerate() {
            *w = if (j as i32) < set { 0 } else { 256 };
        }
        return table;
    }
    let base = (set2 >> 1)
        .wrapping_mul(f)
        .wrapping_sub(set2 << 7)
        .wrapping_add(f);
    let mut acc = 0i32;
    for w in table.iter_mut() {
        let v = (acc >> 1).wrapping_add(base);
        *w = if v > 255 { 256 } else { v.wrapping_add(1) };
        acc = acc.wrapping_add(set2);
    }
    table
}

fn transition2_pixel(a: [u8; 4], b: [u8; 4], w: i32) -> [u8; 4] {
    if w < 2 {
        return b;
    }
    let mut out = [0u8; 4];
    for c in 0..4 {
        let v = i32::from(b[c]) - (((i32::from(b[c]) - i32::from(a[c])) * w) >> 8);
        out[c] = v as u8;
    }
    out
}

#[cfg(test)]
mod blend_tests {
    use super::*;

    fn tex(w: u32, h: u32, px: [u8; 4]) -> Texture {
        Texture {
            width: w,
            height: h,
            rgba: px
                .iter()
                .copied()
                .cycle()
                .take((w * h * 4) as usize)
                .collect(),
        }
    }

    fn solid(w: u32, h: u32, px: [u8; 4]) -> Texture {
        tex(w, h, px)
    }

    #[test]
    fn blend_transition_endpoints_and_midpoint() {
        let from = tex(1, 1, [0, 0, 0, 255]);
        let to = tex(1, 1, [200, 100, 50, 255]);

        assert_eq!(
            blend_transition(&from, &to, 0, None).rgba,
            vec![0, 0, 0, 255],
            "SET=0 uses the from-anchored integer branch"
        );
        assert_eq!(
            blend_transition(&from, &to, 255, None).rgba,
            vec![200, 100, 50, 255],
            "SET=255 → k=256 = bit-exact new image"
        );
        assert_eq!(
            blend_transition(&from, &to, 400, None).rgba,
            vec![200, 100, 50, 255],
            "SET over the cap also clamps to k=256"
        );

        assert_eq!(
            blend_transition(&from, &to, 127, None).rgba,
            vec![100, 50, 25, 255],
            "SET=127 uses the independent pavgb midpoint"
        );
        assert_eq!(
            blend_transition(&from, &to, 128, None).rgba,
            vec![100, 50, 25, 255],
            "SET=128 uses the to-anchored integer branch"
        );
    }

    #[test]
    fn blend_transition_uses_to_size_and_zero_pads_from() {
        let from = tex(1, 1, [255, 255, 255, 255]);
        let to = tex(2, 1, [0, 0, 0, 0]);
        let out = blend_transition(&from, &to, 0, None);
        assert_eq!((out.width, out.height), (2, 1));
        assert_eq!(out.rgba.len(), 8);

        assert_eq!(&out.rgba[0..4], &[254, 254, 254, 254]);
        assert_eq!(&out.rgba[4..8], &[0, 0, 0, 0]);
    }

    #[test]
    fn blend_transition_applies_channel_math_to_transparent_pixels() {
        let from = tex(1, 1, [255, 255, 255, 0]);
        let to = tex(1, 1, [34, 2, 16, 26]);
        let out = blend_transition(&from, &to, 204, None);
        assert_eq!(out.rgba, vec![78, 52, 63, 20]);

        let rev = blend_transition(&to, &from, 204, None);
        assert_eq!(rev.rgba, vec![210, 204, 207, 5]);
    }

    /// `reverse/evidence/cpu_blend_transition.tsv`: the real CGACT TRANSITION handler on red over
    /// blue for every `T` in 0..=256 and on a translucent pair around the branches, on 1x1 (scalar
    /// tail), 2x1 (one MMX pair) and 3x1 (pair + tail) targets, through `blend_transition`.
    #[test]
    fn transition_matches_0474_handler_for_every_t() {
        check_transition(include_str!(
            "../../../../../reverse/evidence/cpu_blend_transition.tsv"
        ));
    }

    /// The same probe on `game/euphoriaHD.exe` (`run_cpu_blend_grid.py --game`, kernel
    /// `0x402aec`): the 2014 build's transition kernel must agree with the port on every row.
    #[test]
    fn transition_matches_game_build_handler_for_every_t() {
        check_transition(include_str!(
            "../../../../../reverse/evidence/cpu_blend_transition_game.tsv"
        ));
    }

    fn check_transition(text: &str) {
        let mut checked = 0;
        for line in text.lines().skip(1).filter(|line| !line.is_empty()) {
            let mut columns = line.split('\t');
            let pair: u8 = columns.next().unwrap().parse().unwrap();
            let width: u32 = columns.next().unwrap().parse().unwrap();
            let t: i64 = columns.next().unwrap().parse().unwrap();
            let pixels: Vec<u8> = columns
                .next()
                .unwrap()
                .split(',')
                .map(|v| v.parse().unwrap())
                .collect();
            let (a, b) = match pair {
                0 => ([0, 0, 255, 255], [255, 0, 0, 255]),
                1 => ([1, 3, 5, 10], [200, 100, 50, 20]),
                _ => panic!("pair {pair}"),
            };
            let from = Texture {
                width,
                height: 1,
                rgba: a.repeat(width as usize),
            };
            let to = Texture {
                width,
                height: 1,
                rgba: b.repeat(width as usize),
            };
            assert_eq!(
                blend_transition(&from, &to, t, None).rgba,
                pixels,
                "pair={pair} width={width} T={t}"
            );
            checked += 1;
        }
        assert_eq!(checked, 3 * 257 + 3 * 9);
    }

    fn blend_reference(from: &Texture, to: &Texture, blend: i64) -> Texture {
        let f = (blend.clamp(0, 255) as u32) + 1;
        let (w, h) = (to.width, to.height);
        let mut out = vec![0u8; (w as usize) * (h as usize) * 4];
        for y in 0..h as usize {
            for x in 0..w as usize {
                let d = (y * w as usize + x) * 4;
                let ti = if d + 4 <= to.rgba.len() { d } else { 0 };
                let fi = if x < from.width as usize && y < from.height as usize {
                    (y * from.width as usize + x) * 4
                } else {
                    usize::MAX
                };
                let mut px_to = [0u8; 4];
                let mut px_from = [0u8; 4];
                for c in 0..4 {
                    px_to[c] = to.rgba.get(ti + c).copied().unwrap_or(0);
                    px_from[c] = if fi == usize::MAX {
                        0
                    } else {
                        from.rgba.get(fi + c).copied().unwrap_or(0)
                    };
                }
                let scalar_tail = w % 2 == 1 && x == w as usize - 1;
                out[d..d + 4].copy_from_slice(&transition_pixel(px_from, px_to, f, scalar_tail));
            }
        }
        Texture {
            width: w,
            height: h,
            rgba: out,
        }
    }

    #[test]
    fn blend_transition_span_optimization_is_bit_exact() {
        let mut seed = 0x1234_5678_9abc_def0u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for case in 0..64 {
            let tw = 1 + (next() % 37) as u32;
            let th = 1 + (next() % 29) as u32;
            let fw = 1 + (next() % 41) as u32;
            let fh = 1 + (next() % 33) as u32;
            let mut to = Texture {
                width: tw,
                height: th,
                rgba: vec![0; (tw * th * 4) as usize],
            };
            let mut from = Texture {
                width: fw,
                height: fh,
                rgba: vec![0; (fw * fh * 4) as usize],
            };
            for byte in to.rgba.iter_mut() {
                *byte = (next() % 256) as u8;
            }
            for byte in from.rgba.iter_mut() {
                *byte = (next() % 256) as u8;
            }

            if case % 3 == 0 {
                let y = (next() % th as u64) as usize;
                for byte in &mut to.rgba[y * tw as usize * 4..(y + 1) * tw as usize * 4] {
                    *byte = 0;
                }
            }
            let blend = (next() % 257) as i64;
            assert_eq!(
                blend_transition(&from, &to, blend, None),
                blend_reference(&from, &to, blend),
                "case {case} (to {tw}x{th}, from {fw}x{fh}, blend {blend})"
            );
        }
    }

    #[test]
    fn transition_into_writes_only_anchored_rect() {
        let base = solid(4, 4, [10, 20, 30, 255]);
        let from = solid(2, 2, [0, 0, 0, 255]);
        let to = solid(2, 2, [200, 100, 50, 255]);

        let out = transition_into(base.clone(), &from, &to, 1, 1, 255);
        let px = |x: usize, y: usize| {
            let i = (y * 4 + x) * 4;
            &out.rgba[i..i + 4]
        };
        assert_eq!(px(1, 1), &[200, 100, 50, 255]);
        assert_eq!(px(2, 2), &[200, 100, 50, 255]);
        assert_eq!(
            px(0, 0),
            &[10, 20, 30, 255],
            "outside the rect keeps the target's old pixels"
        );
        assert_eq!(px(3, 3), &[10, 20, 30, 255]);

        let out = transition_into(base.clone(), &from, &to, -1, -1, 255);
        let px = |x: usize, y: usize| {
            let i = (y * 4 + x) * 4;
            &out.rgba[i..i + 4]
        };
        assert_eq!(
            px(0, 0),
            &[200, 100, 50, 255],
            "source (1,1) lands at target (0,0)"
        );
        assert_eq!(
            px(3, 0),
            &[10, 20, 30, 255],
            "outside the rect is unchanged"
        );
    }

    #[test]
    fn transition2_endpoints_copy_sources() {
        let base = solid(2, 2, [1, 2, 3, 4]);
        let from = solid(2, 2, [200, 0, 0, 255]);
        let to = solid(2, 2, [0, 100, 0, 128]);
        let mask = solid(2, 2, [0, 0, 0, 255]);
        let a = transition2_into(base.clone(), &from, &to, &mask, 0, 0, 0, 256);
        assert_eq!(&a.rgba[0..4], &[200, 0, 0, 255]);
        let b = transition2_into(base.clone(), &from, &to, &mask, 0, 0, 255, 256);
        assert_eq!(&b.rgba[0..4], &[0, 100, 0, 128]);
    }

    #[test]
    fn transition2_hard_threshold_uses_mask_blue() {
        let base = solid(2, 1, [0, 0, 0, 0]);
        let from = solid(2, 1, [200, 0, 0, 255]);
        let to = solid(2, 1, [0, 100, 0, 255]);

        let mask = Texture {
            width: 2,
            height: 1,
            rgba: vec![0, 0, 0, 255, 0, 0, 255, 255],
        };
        let out = transition2_into(base.clone(), &from, &to, &mask, 0, 0, 128, 256);
        assert_eq!(&out.rgba[0..4], &[0, 100, 0, 255], "mask=0 → source B");
        assert_eq!(&out.rgba[4..8], &[200, 0, 0, 255], "mask=255 → source A");
    }

    #[test]
    fn transition2_zero_contrast_is_uniform_blend() {
        let a = [200u8, 0, 0, 255];
        let b = [0u8, 100, 0, 255];
        let table = transition2_weight_table(128, 0);

        assert_eq!(table[0], 129);
        assert_eq!(table[255], 129);
        let out = transition2_pixel(a, b, table[0]);

        assert_eq!(out[0], 101);
        assert_eq!(out[1], 50);
    }

    /// `p0_transition2_vectors.json` (real CGACT TRANSITION2 on both builds, kernel `0x4363f4`,
    /// LUT builder `0x436860`): the builder's table for eight (SET, SET2) pairs, the SET sweep
    /// (SET2 absent), the SET2 sweep (SET=64), the mask sweep (SET=64, SET2=128, mask blue
    /// byte) and the 1440-case grid (SET from -50 to 256, SET2 absent/0..300, mask byte,
    /// three A/B pairs) replay exactly through `transition2_into`; the game-build evidence is
    /// identical (`_game_diff`: 6/6 cases, 0 leaves) and the kernel, builder and table twins
    /// are the generator-paired addresses.
    #[test]
    fn transition2_sweeps_match_the_kernel_on_both_builds() {
        use crate::test_evidence::{get, ints, rows};
        let a = [200u8, 100, 50, 255];
        let b = [50u8, 60, 70, 255];
        let px = |path: String, ev: &[(String, String)]| -> [u8; 4] {
            let v = ints(get(ev, &path));
            [v[0] as u8, v[1] as u8, v[2] as u8, v[3] as u8]
        };
        // the port's entry point with the evidence's layer roles: D (base) <- blend(A, B, mask C).
        // The evidence is engine BGRA; the port's textures are RGBA.
        let rgba = |bgra: [u8; 4]| [bgra[2], bgra[1], bgra[0], bgra[3]];
        let run = |set: i64, set2: i64, a: [u8; 4], b: [u8; 4], mask: u8| -> [u8; 4] {
            let out = transition2_into(
                tex(2, 2, [9, 9, 9, 255]),
                &tex(2, 2, rgba(a)),
                &tex(2, 2, rgba(b)),
                &tex(2, 2, rgba([mask, 0, 0, 255])),
                0,
                0,
                set,
                set2,
            );
            rgba([out.rgba[0], out.rgba[1], out.rgba[2], out.rgba[3]])
        };
        let lut_indices = [0usize, 1, 2, 3, 63, 127, 199, 255];
        let check = |ev: &[(String, String)]| {
            assert_eq!(get(ev, "roles.result_layer"), "\"ID4\"");
            assert_eq!(get(ev, "roles.flag_set"), "true");
            assert_eq!(get(ev, "roles.id4_alpha_ignored"), "true");
            assert_eq!(get(ev, "roles.set2_0_equals_absent"), "true");
            assert_eq!(get(ev, "grid_model"), "\"exact\"");
            let has = |path: String| ev.iter().any(|(k, _)| *k == path);
            // the builder's table per (SET, SET2): T[0..3], T[63], T[127], T[199], T[255]
            let mut luts = 0;
            while has(format!("lut.{luts}.set")) {
                let set: i64 = get(ev, &format!("lut.{luts}.set")).parse().unwrap();
                let set2: i64 = get(ev, &format!("lut.{luts}.set2")).parse().unwrap();
                let f = 256i32.wrapping_sub((set as i32).min(255));
                let table = transition2_weight_table(f, set2 as i32);
                let want = ints(get(ev, &format!("lut.{luts}.entries")));
                for (i, w) in lut_indices.into_iter().zip(want) {
                    assert_eq!(table[i], w as i32, "lut {set}/{set2} T[{i}]");
                }
                luts += 1;
            }
            assert_eq!(luts, 8);
            // every grid case (SET x SET2 x mask x A/B pair) replays through the port
            let mut grid = 0;
            while has(format!("grid.{grid}.set")) {
                let base = format!("grid.{grid}");
                let set: i64 = get(ev, &format!("{base}.set")).parse().unwrap();
                let set2: i64 = if get(ev, &format!("{base}.set2")) == "null" {
                    0
                } else {
                    get(ev, &format!("{base}.set2")).parse().unwrap()
                };
                let mask: u8 = get(ev, &format!("{base}.mask")).parse().unwrap();
                let av = ints(get(ev, &format!("{base}.a")));
                let bv = ints(get(ev, &format!("{base}.b")));
                let a_ = [av[0] as u8, av[1] as u8, av[2] as u8, av[3] as u8];
                let b_ = [bv[0] as u8, bv[1] as u8, bv[2] as u8, bv[3] as u8];
                assert_eq!(
                    px(format!("{base}.out"), ev),
                    run(set, set2, a_, b_, mask),
                    "{base}"
                );
                grid += 1;
            }
            assert_eq!(grid, 1440);
            for set in [0, 1, 2, 32, 64, 128, 200, 254, 255, 256, 300] {
                assert_eq!(
                    px(format!("set_sweep.{set}"), ev),
                    run(set, 0, a, b, 128),
                    "SET={set}"
                );
            }
            for set2 in [0, 1, 32, 64, 128, 200, 255, 256] {
                assert_eq!(
                    px(format!("set2_sweep.{set2}"), ev),
                    run(64, set2, a, b, 128),
                    "SET2={set2}"
                );
            }
            for mask in [0, 1, 32, 64, 127, 128, 200, 255] {
                assert_eq!(
                    px(format!("mask_sweep.{mask}"), ev),
                    run(64, 128, a, b, mask as u8),
                    "mask={mask}"
                );
            }
        };
        check(&rows(include_str!(
            "../../../../../reverse/evidence/p0_transition2_vectors.flat.tsv"
        )));
        let game = rows(include_str!(
            "../../../../../reverse/evidence/p0_transition2_vectors_game.flat.tsv"
        ));
        check(&game);
        let diff = rows(include_str!(
            "../../../../../reverse/evidence/p0_transition2_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "7");
        assert_eq!(get(&diff, "compared_cases"), "7");
        let check = rows(include_str!(
            "../../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        assert_eq!(
            get(&diff, "twins.kernel"),
            get(&check, "paired.transition2_kernel.game")
        );
        assert_eq!(
            get(&diff, "twins.builder"),
            get(&check, "paired.transition2_lut.game")
        );
        let normalized = rows(include_str!(
            "../../../../../reverse/evidence/sdk_game_map_normalized.flat.tsv"
        ));
        assert_eq!(
            get(&diff, "twins.table"),
            get(&normalized, "0x436860.operands.0x767060")
        );
    }

    #[test]
    fn transition2_pads_narrow_b_and_mask_with_zero() {
        let base = solid(2, 1, [9, 9, 9, 255]);
        let from = solid(3, 1, [100, 110, 120, 255]);

        let to = Texture {
            width: 1,
            height: 2,
            rgba: vec![10, 20, 30, 255, 200, 250, 240, 255],
        };
        let mask = Texture {
            width: 1,
            height: 2,
            rgba: vec![0, 0, 255, 255, 0, 0, 255, 255],
        };

        let out = transition2_into(base, &from, &to, &mask, -1, 0, 255, 0);
        assert_eq!(
            &out.rgba[0..4],
            &[0, 0, 0, 0],
            "out-of-bounds B reads zero; the second row must not be read"
        );
        assert_eq!(
            &out.rgba[4..8],
            &[0, 0, 0, 0],
            "source x=2 is likewise out of bounds"
        );
    }
}

pub fn apply_vertical(texture: &mut Texture) {
    yu_gfx::surface::PixelTransform::Vertical.apply(texture);
}

#[cfg(test)]
mod flip_tests {
    use super::*;

    fn tex2x2() -> Texture {
        Texture {
            width: 2,
            height: 2,
            rgba: vec![
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 128,
            ],
        }
    }

    #[test]
    fn vertical_swaps_rows_only() {
        let mut t = tex2x2();
        apply_vertical(&mut t);
        assert_eq!(
            &t.rgba[0..4],
            &[0, 0, 255, 255],
            "new row 0 = old row 1, left"
        );
        assert_eq!(
            &t.rgba[4..8],
            &[255, 255, 255, 128],
            "new row 0 = old row 1, right"
        );
        assert_eq!(
            &t.rgba[8..12],
            &[255, 0, 0, 255],
            "new row 1 = old row 0, left"
        );
        assert_eq!(
            &t.rgba[12..16],
            &[0, 255, 0, 255],
            "new row 1 = old row 0, right"
        );
    }

    #[test]
    fn horizontal_swaps_columns_only_and_roundtrips() {
        let mut t = tex2x2();
        apply_horizontal(&mut t);
        assert_eq!(
            &t.rgba[0..4],
            &[0, 255, 0, 255],
            "new row 0 left = old row 0 right"
        );
        assert_eq!(
            &t.rgba[8..12],
            &[255, 255, 255, 128],
            "new row 1 left = old row 1 right"
        );
        apply_horizontal(&mut t);
        assert_eq!(t.rgba, tex2x2().rgba, "two horizontal flips must restore");
    }

    #[test]
    fn vertical_is_involution() {
        let mut t = tex2x2();
        apply_vertical(&mut t);
        apply_vertical(&mut t);
        assert_eq!(t.rgba, tex2x2().rgba, "two vertical flips must restore");
    }
}

#[cfg(test)]
mod extent_tests {
    use super::*;

    fn tex(w: u32, h: u32) -> Texture {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                rgba.extend_from_slice(&[(x * 10) as u8, (y * 10) as u8, 7, 255]);
            }
        }
        Texture {
            width: w,
            height: h,
            rgba,
        }
    }

    fn px(t: &Texture, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * t.width + x) * 4) as usize;
        [t.rgba[i], t.rgba[i + 1], t.rgba[i + 2], t.rgba[i + 3]]
    }

    #[test]
    fn resize_follows_official_geometry() {
        let mut t = tex(10, 10);

        apply_resize(&mut t, 5, 2, -3, -1).unwrap();
        assert_eq!((t.width, t.height), (12, 11), "newW=srcW+X+X2");

        assert_eq!(
            px(&t, 0, 0),
            [128, 128, 128, 0],
            "the expanded area is the engine's 0x80808000 fill (RE-EUPHORIA.md §7.7b)"
        );
        assert_eq!(
            px(&t, 5, 2),
            [0, 0, 7, 255],
            "original (0,0) lands at (X,Y)"
        );
        assert_eq!(px(&t, 6, 3), [10, 10, 7, 255], "original (1,1)");
    }

    #[test]
    fn resize_negative_margin_crops() {
        let mut t = tex(10, 10);

        apply_resize(&mut t, -4, -3, 0, 0).unwrap();
        assert_eq!((t.width, t.height), (6, 7));

        assert_eq!(px(&t, 0, 0), [40, 30, 7, 255]);
    }

    #[test]
    fn resize_rejects_non_positive_and_too_large() {
        let mut t = tex(10, 10);
        assert!(
            apply_resize(&mut t, -20, 0, 0, 0).is_err(),
            "newW<1 should error"
        );
        assert!(
            apply_resize(&mut t, 9000, 0, 0, 0).is_err(),
            "above 0x2000 should error"
        );
    }

    #[test]
    fn trim_removes_fully_transparent_edges() {
        let mut t = Texture {
            width: 4,
            height: 4,
            rgba: vec![0; 4 * 4 * 4],
        };
        for y in 1..3 {
            for x in 1..3 {
                let i = ((y * 4 + x) * 4) as usize;
                t.rgba[i] = 9;
                t.rgba[i + 3] = 255;
            }
        }
        apply_trim(&mut t, 15);
        assert_eq!((t.width, t.height), (2, 2));
        assert_eq!(px(&t, 0, 0), [9, 0, 0, 255]);
    }

    #[test]
    fn trim_honours_direction_mask() {
        let mut t = Texture {
            width: 2,
            height: 3,
            rgba: vec![0; 2 * 3 * 4],
        };

        for y in 1..3 {
            for x in 0..2 {
                let i = ((y * 2 + x) * 4) as usize;
                t.rgba[i + 3] = 255;
            }
        }
        apply_trim(&mut t, 8);
        assert_eq!(t.height, 2, "crops the top edge only");
        assert_eq!(t.width, 2, "width unchanged");
    }

    #[test]
    fn trim_zero_mask_is_noop() {
        let mut t = Texture {
            width: 4,
            height: 4,
            rgba: vec![0; 4 * 4 * 4],
        };
        for y in 1..3 {
            for x in 1..3 {
                let i = ((y * 4 + x) * 4) as usize;
                t.rgba[i] = 9;
                t.rgba[i + 3] = 255;
            }
        }
        let before = t.rgba.clone();
        apply_trim(&mut t, 0);
        assert_eq!((t.width, t.height), (4, 4));
        assert_eq!(t.rgba, before);
    }

    /// `reverse/evidence/p0_tone_kernel_vectors.json` `meido.samples` (real `0x42ef58`): the
    /// four shared sample pixels after each edge SET. The engine stores BGRA and `SET` is
    /// `0xRRGGBB`; the port's texture is RGBA, so every pixel is swapped on the way in and out.
    #[test]
    fn meido_matches_0474_unicorn_vectors() {
        use crate::test_evidence::{get, nested_u8, rows};
        let evidence = rows(include_str!(
            "../../../../../reverse/evidence/p0_tone_kernel_vectors.flat.tsv"
        ));
        let to_rgba = |bgra: &[u8]| -> Vec<u8> {
            bgra.chunks_exact(4)
                .flat_map(|px| [px[2], px[1], px[0], px[3]])
                .collect()
        };
        let sample = [
            [0u8, 64, 128, 7],
            [127, 128, 255, 200],
            [10, 100, 250, 0],
            [255, 0, 1, 255],
        ];
        let mut checked = 0;
        for key in [
            "0x0", "0x10101", "0x4080c0", "0x7f7f7f", "0x808080", "0x818181", "0xffffff",
            "0xff0080", "0xff40",
        ] {
            let set = i64::from_str_radix(key.trim_start_matches("0x"), 16).unwrap();
            let mut t = Texture {
                width: 2,
                height: 2,
                rgba: to_rgba(&sample.iter().flatten().copied().collect::<Vec<u8>>()),
            };
            apply_meido(&mut t, set);
            let want = to_rgba(&nested_u8(get(&evidence, &format!("meido.samples.{key}"))));
            assert_eq!(t.rgba, want, "SET={key}");
            checked += 4;
        }
        assert_eq!(checked, 36);
    }

    #[test]
    fn meido_default_gain_is_identity() {
        let mut t = tex(2, 2);
        let before = t.rgba.clone();
        apply_meido(&mut t, 0x0080_8080);
        assert_eq!(t.rgba, before);
    }
}
