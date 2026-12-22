use yu_gfx::surface::kernels::KernelBuild;
use yu_gfx::surface::kernels::KernelPath;
use yu_gfx::surface::kernels::RowKernel;
use yu_gfx::surface::kernels::blend;
use yu_test_support::evidence;
use yu_test_support::repo_str;

use super::kernels::check_capture;
use super::kernels::check_rows;
use super::kernels::mode;
use super::kernels::parse;
use super::kernels::rgba_mm3;

#[test]
fn blend_row_matches_per_pixel_blend() {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut checked = 0;
    for m in [0, 1, 2, 3, 4, 5, 6, 7, 8, 9] {
        for flag7e in [false, true] {
            for a in [1i16, 85, 128, 200, 255, 256] {
                for (offset, width) in [(0usize, 5usize), (4, 5), (0, 4), (12, 3), (8, 1), (20, 7)] {
                    let mut mm3 = [0u32; 4];
                    for _ in 0..3 {
                        let src: Vec<u8> = (0..width * 4).map(|_| (next() & 0xff) as u8).collect();
                        let mut row_a: Vec<u8> = (0..width * 4).map(|_| (next() & 0xff) as u8).collect();
                        let mut row_b = row_a.clone();
                        let mut per = RowKernel::new(mode(m), a, flag7e, offset, width).with_mm3(mm3);
                        let mut whole = RowKernel::new(mode(m), a, flag7e, offset, width).with_mm3(mm3);
                        for (d, s) in row_a.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                            let out = per.blend((*d).try_into().unwrap(), s.try_into().unwrap());
                            d.copy_from_slice(&out);
                        }
                        whole.blend_row(&mut row_b, &src);
                        assert_eq!(
                            row_a, row_b,
                            "mode {m} flag7e {flag7e} a {a} offset {offset} width {width}"
                        );
                        assert_eq!(per.mm3(), whole.mm3());
                        mm3 = whole.mm3();
                        checked += width;
                    }
                }
            }
        }
    }
    assert!(checked > 5_000, "{checked} pixels compared");
}

#[test]
fn blend_kernels_match_0474_compositor_grid() {
    let grid = repo_str!("/reverse/evidence/cpu_blend_grid.tsv");
    let mut checked = 0;
    for row in parse(grid) {
        let [m, dst, src, a, sa, flag7e, r, g, b, al] = <[i32; 10]>::try_from(row.clone()).unwrap();
        let got = blend(yu_gfx::surface::kernels::BlendParams {
            dst: [dst as u8, dst as u8, dst as u8, 255],
            src: [src as u8, src as u8, src as u8, sa as u8],
            mode: mode(m),
            layer_a: a,
            pixel_alpha: flag7e == 1,
            path: KernelPath::Mmx,
            carry: &mut [0; 4],
            build: KernelBuild::Sdk,
        });
        assert_eq!(got, [r as u8, g as u8, b as u8, al as u8], "grid {row:?}");
        checked += 1;
    }
    assert_eq!(checked, 23040);
}

#[test]
fn game_build_blend_grids_match_the_kernels_and_the_sdk_run() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::ints;

    let mm3 = evidence!("cpu_blend_mm3_game.flat.tsv");
    assert_eq!(get(&mm3, "kernel"), "\"0x4020f8\"");
    let bytes = |v: i64| {
        let v = if v < 0 { 0 } else { v as u32 };
        [v & 0xff, (v >> 8) & 0xff, (v >> 16) & 0xff, (v >> 24) & 0xff]
    };
    let entries = ints(get(&mm3, "grid"));
    assert_eq!(entries.len(), 23040 * 7);
    let grid = repo_str!("/reverse/evidence/cpu_blend_grid_game.tsv");
    let mut checked = 0;
    for (row, entry) in parse(grid).iter().zip(entries.chunks(7)) {
        assert_eq!(row.len(), 22);
        let [m, dst, src, a, sa, flag7e, r, g, b, al] = <[i32; 10]>::try_from(row[..10].to_vec()).unwrap();
        assert_eq!(
            entry[..6],
            [
                i64::from(m),
                i64::from(dst),
                i64::from(src),
                i64::from(a),
                i64::from(sa),
                i64::from(flag7e)
            ],
            "mm3 entries follow the grid order"
        );
        let ran = m == 0 && flag7e == 1 && a >= 256;
        assert_eq!(
            entry[6] >= 0,
            ran,
            "only the per-pixel Normal A>=256 cells enter 0x4020f8"
        );
        let got = blend(yu_gfx::surface::kernels::BlendParams {
            dst: [dst as u8, dst as u8, dst as u8, 255],
            src: [src as u8, src as u8, src as u8, sa as u8],
            mode: mode(m),
            layer_a: a,
            pixel_alpha: flag7e == 1,
            path: KernelPath::Mmx,
            carry: &mut rgba_mm3(bytes(entry[6])),
            build: KernelBuild::Game,
        });
        assert_eq!(got, [r as u8, g as u8, b as u8, al as u8], "game grid {row:?}");
        checked += 1;
    }
    assert_eq!(checked, 23040);
    check_rows(
        repo_str!("/reverse/evidence/cpu_blend_rows_game.tsv"),
        KernelBuild::Game,
        Some(&mm3),
    );
    let capture = ints(get(&mm3, "capture"));
    assert_eq!(capture.len(), 28 * 5);
    assert!(capture.chunks(5).all(|e| e[4] <= 0), "{capture:?}");
    check_capture(
        repo_str!("/reverse/evidence/cpu_blend_capture_game.tsv"),
        KernelBuild::Game,
    );
    let report = evidence!("cpu_blend_grid_game_diff.flat.tsv");
    let data = |text: &str, columns: usize| -> Vec<String> {
        text.lines()
            .filter(|l| {
                !l.is_empty()
                    && !l.contains("\tx\t")
                    && !l.starts_with("mode\t")
                    && !l.starts_with("width\t")
                    && !l.starts_with("pair\t")
            })
            .map(|l| l.split('\t').take(columns).collect::<Vec<_>>().join("\t"))
            .collect()
    };
    for (stem, sdk_text, game_text, columns) in [
        (
            "cpu_blend_grid",
            repo_str!("/reverse/evidence/cpu_blend_grid.tsv"),
            grid,
            10,
        ),
        (
            "cpu_blend_rows",
            repo_str!("/reverse/evidence/cpu_blend_rows.tsv"),
            repo_str!("/reverse/evidence/cpu_blend_rows_game.tsv"),
            17,
        ),
        (
            "cpu_blend_capture",
            repo_str!("/reverse/evidence/cpu_blend_capture.tsv"),
            repo_str!("/reverse/evidence/cpu_blend_capture_game.tsv"),
            17,
        ),
        (
            "cpu_blend_transition",
            repo_str!("/reverse/evidence/cpu_blend_transition.tsv"),
            repo_str!("/reverse/evidence/cpu_blend_transition_game.tsv"),
            4,
        ),
    ] {
        let (sdk, game) = (data(sdk_text, columns), data(game_text, columns));
        let identical = sdk.iter().zip(&game).filter(|(a, b)| a == b).count();
        let different = sdk.len().max(game.len()) - identical;
        assert_eq!(
            int(get(&report, &format!("{stem}.sdk_rows"))),
            sdk.len() as i64,
            "{stem}"
        );
        assert_eq!(
            int(get(&report, &format!("{stem}.game_rows"))),
            game.len() as i64,
            "{stem}"
        );
        assert_eq!(
            int(get(&report, &format!("{stem}.identical"))),
            identical as i64,
            "{stem}"
        );
        assert_eq!(
            int(get(&report, &format!("{stem}.different"))),
            different as i64,
            "{stem}"
        );
    }
    let differences = "cpu_blend_grid.first_differences";
    let mut shown = 0;
    for i in yu_test_support::evidence::children(&report, differences) {
        let sdk = ints(get(&report, &format!("{differences}.{i}.sdk")));
        let game = ints(get(&report, &format!("{differences}.{i}.game")));
        assert!(
            (game[0] == 0 && game[5] == 1) || (game[0] == 5 && game[3] == 256 && game[5] == 0),
            "unexpected game difference {game:?}"
        );
        assert_ne!(sdk, game);
        shown += 1;
    }
    assert_eq!(shown, 8, "the report lists its first eight differences");
}

#[test]
fn bgra_target_stream_matches_rgba_stream_byte_for_byte() {
    use yu_gfx::surface::engine_row::UnmaskedRowParams;
    use yu_gfx::surface::engine_row::UnmaskedRowStream;
    use yu_gfx::surface::engine_row::bgra_swap_rb_in_place;

    let mut seed = 0x1234_5678_9abc_def0u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for mode_code in [0u8, 1, 3, 5, 6, 13, 20] {
        for job67 in [false, true] {
            for layer_a in [0i32, 1, 127, 255, 256] {
                let params = UnmaskedRowParams {
                    mode_code,
                    job67,
                    layer_a,
                    build: KernelBuild::Game,
                };
                let mut rgba_stream = UnmaskedRowStream::new(params);
                let mut bgra_stream = UnmaskedRowStream::new(params);
                let mut rgba_canvas = vec![0x55u8; 64 * 5 * 4];
                let mut bgra_canvas = rgba_canvas.clone();
                bgra_swap_rb_in_place(&mut bgra_canvas);
                for row in 0..64 {
                    let src: Vec<u8> = (0..5 * 4).map(|_| (next() & 0xff) as u8).collect();
                    let mut dst_a = rgba_canvas[row * 20..(row + 1) * 20].to_vec();
                    let off = row * 20 + if row % 2 == 0 { 0 } else { 4 };
                    rgba_stream.blend_row(&mut dst_a, &src, off);
                    rgba_canvas[row * 20..(row + 1) * 20].copy_from_slice(&dst_a);
                    bgra_stream.blend_row_bgra_target(&mut bgra_canvas[row * 20..(row + 1) * 20], &src, off);
                }
                bgra_swap_rb_in_place(&mut bgra_canvas);
                assert_eq!(
                    rgba_canvas, bgra_canvas,
                    "mode={mode_code} job67={job67} layer_a={layer_a}"
                );
            }
        }
    }
}
