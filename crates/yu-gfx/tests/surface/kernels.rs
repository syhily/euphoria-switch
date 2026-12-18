use yu_gfx::BlendMode;
use yu_test_support::{evidence, repo_str};
fn rgba(px: [u8; 4]) -> [u8; 4] {
    [px[2], px[1], px[0], px[3]]
}

fn rgba_mm3(b: [u32; 4]) -> [u32; 4] {
    [b[2], b[1], b[0], b[3]]
}

use std::collections::BTreeMap;

use yu_gfx::surface::kernels::*;

fn parse(text: &str) -> Vec<Vec<i32>> {
    text.lines()
        .skip(1)
        .filter(|line| !line.is_empty())
        .map(|line| {
            line.split('\t')
                .map(|v| v.parse().expect("integer cell"))
                .collect()
        })
        .collect()
}

fn mode(code: i32) -> BlendMode {
    BlendMode::from_code(i64::from(code)).unwrap()
}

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
                for (offset, width) in [(0usize, 5usize), (4, 5), (0, 4), (12, 3), (8, 1), (20, 7)]
                {
                    let mut mm3 = [0u32; 4];
                    for _ in 0..3 {
                        let src: Vec<u8> = (0..width * 4).map(|_| (next() & 0xff) as u8).collect();
                        let mut row_a: Vec<u8> =
                            (0..width * 4).map(|_| (next() & 0xff) as u8).collect();
                        let mut row_b = row_a.clone();
                        let mut per =
                            RowKernel::new(mode(m), a, flag7e, offset, width).with_mm3(mm3);
                        let mut whole =
                            RowKernel::new(mode(m), a, flag7e, offset, width).with_mm3(mm3);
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
        let got = blend(
            [dst as u8, dst as u8, dst as u8, 255],
            [src as u8, src as u8, src as u8, sa as u8],
            mode(m),
            a,
            flag7e == 1,
            KernelPath::Mmx,
            &mut [0; 4],
            KernelBuild::Sdk,
        );
        assert_eq!(got, [r as u8, g as u8, b as u8, al as u8], "grid {row:?}");
        checked += 1;
    }
    assert_eq!(checked, 23040);
}

#[test]
fn game_build_blend_grids_match_the_kernels_and_the_sdk_run() {
    use yu_test_support::evidence::{get, int, ints};
    let mm3 = evidence!("cpu_blend_mm3_game.flat.tsv");
    assert_eq!(get(&mm3, "kernel"), "\"0x4020f8\"");
    let bytes = |v: i64| {
        let v = if v < 0 { 0 } else { v as u32 };
        [
            v & 0xff,
            (v >> 8) & 0xff,
            (v >> 16) & 0xff,
            (v >> 24) & 0xff,
        ]
    };
    let entries = ints(get(&mm3, "grid"));
    assert_eq!(entries.len(), 23040 * 7);
    let grid = repo_str!("/reverse/evidence/cpu_blend_grid_game.tsv");
    let mut checked = 0;
    for (row, entry) in parse(grid).iter().zip(entries.chunks(7)) {
        assert_eq!(row.len(), 22);
        let [m, dst, src, a, sa, flag7e, r, g, b, al] =
            <[i32; 10]>::try_from(row[..10].to_vec()).unwrap();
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
        let got = blend(
            [dst as u8, dst as u8, dst as u8, 255],
            [src as u8, src as u8, src as u8, sa as u8],
            mode(m),
            a,
            flag7e == 1,
            KernelPath::Mmx,
            &mut rgba_mm3(bytes(entry[6])),
            KernelBuild::Game,
        );
        assert_eq!(
            got,
            [r as u8, g as u8, b as u8, al as u8],
            "game grid {row:?}"
        );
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
fn game_build_blend_modes_match_the_kernels_and_the_sdk_run() {
    use yu_test_support::evidence::{get, int, ints};
    let game = evidence!("p1_math3d_and_blends_vectors_game.flat.tsv");
    let sdk = evidence!("p1_math3d_and_blends_vectors.flat.tsv");
    let diff = evidence!("p1_math3d_and_blends_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "euphoria_hd_math3d.identical"), "true");
    assert_eq!(get(&diff, "cpu_compositor_blends.identical"), "false");
    assert_eq!(get(&diff, "differing_leaves"), "1");
    assert_eq!(
        get(&diff, "leaves.0.path"),
        "\"cpu_compositor_blends.mode5_screen.cases.0.rgba\""
    );
    let px = |v: Vec<i64>, alpha: u8| [v[0] as u8, v[1] as u8, v[2] as u8, alpha];
    let mut checked = 0;
    for (path, _) in &sdk {
        let Some(case) = path
            .strip_prefix("cpu_compositor_blends.")
            .and_then(|r| r.strip_suffix(".rgba"))
        else {
            continue;
        };
        let (label, idx) = case.rsplit_once(".cases.").unwrap();
        let base = format!("cpu_compositor_blends.{label}");
        let cbase = format!("{base}.cases.{idx}");
        let m = int(get(&sdk, &format!("{base}.mode"))) as i32;
        let dst = ints(get(&sdk, &format!("{base}.dst")));
        let src = ints(get(&sdk, &format!("{base}.src_rgb")));
        let (f7e, a, sa) = (
            int(get(&sdk, &format!("{cbase}.flag7e"))),
            int(get(&sdk, &format!("{cbase}.A"))),
            int(get(&sdk, &format!("{cbase}.sa"))),
        );
        let rgba = |e: &[(String, String)]| -> [u8; 4] {
            let v = ints(get(e, path));
            [v[0] as u8, v[1] as u8, v[2] as u8, v[3] as u8]
        };
        assert_eq!(
            blend(
                px(dst.clone(), 255),
                px(src.clone(), sa as u8),
                mode(m),
                a as i32,
                f7e == 1,
                KernelPath::Mmx,
                &mut [0; 4],
                KernelBuild::Game
            ),
            rgba(&game),
            "{path}"
        );
        assert_eq!(
            blend(
                px(dst, 255),
                px(src, sa as u8),
                mode(m),
                a as i32,
                f7e == 1,
                KernelPath::Mmx,
                &mut [0; 4],
                KernelBuild::Sdk
            ),
            rgba(&sdk),
            "{path}"
        );
        checked += 1;
    }
    assert_eq!(checked, 40);
}

#[test]
fn row_kernel_matches_0474_compositor_rows() {
    check_rows(
        repo_str!("/reverse/evidence/cpu_blend_rows.tsv"),
        KernelBuild::Sdk,
        None,
    );
    check_capture(
        repo_str!("/reverse/evidence/cpu_blend_capture.tsv"),
        KernelBuild::Sdk,
    );
}

fn check_capture(text: &str, build: KernelBuild) {
    let mut cells: BTreeMap<(i32, i32, i32, i32), Vec<Vec<i32>>> = BTreeMap::new();
    for row in parse(text) {
        let [w, m, a, flag7e, x] = <[i32; 5]>::try_from(row[..5].to_vec()).unwrap();
        cells.entry((w, m, a, flag7e)).or_default().push(row);
        assert_eq!(x as usize, cells[&(w, m, a, flag7e)].len() - 1, "x order");
    }
    let mut checked = 0;
    for ((w, m, a, flag7e), pixels) in &cells {
        assert_eq!(pixels.len(), *w as usize);
        let mut kernel =
            RowKernel::new(mode(*m), *a as i16, *flag7e == 1, 0, *w as usize).with_build(build);
        for row in pixels {
            let px: Vec<u8> = row[5..13].iter().map(|v| *v as u8).collect();
            let want: Vec<u8> = row[13..17].iter().map(|v| *v as u8).collect();
            assert_eq!(
                kernel.blend(
                    rgba(px[0..4].try_into().unwrap()),
                    rgba(px[4..8].try_into().unwrap())
                ),
                rgba(<[u8; 4]>::try_from(want).unwrap()),
                "capture {row:?}"
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 76);
}

fn check_rows(text: &str, build: KernelBuild, mm3: Option<&[(String, String)]>) {
    use yu_test_support::evidence::{get, ints};
    let meta = repo_str!("/reverse/evidence/cpu_blend_rows.json");
    let (group_w, src_w, src_x) = (7, 5, 1);
    assert!(meta.contains("\"group\":[7,5]") && meta.contains("\"src\":[5,4,1,1]"));
    let entries: BTreeMap<(i32, i32, i32), [u32; 4]> = match mm3 {
        Some(rows) => {
            let values = ints(get(rows, "rows"));
            assert_eq!(values.len(), 60 * 4);
            values
                .chunks(4)
                .map(|e| {
                    let ran = e[0] == 0 && e[2] == 1 && e[1] >= 256;
                    assert_eq!(e[3] >= 0, ran, "rows probe mm3 entries");
                    let v = if e[3] < 0 { 0 } else { e[3] as u32 };
                    (
                        (e[0] as i32, e[1] as i32, e[2] as i32),
                        rgba_mm3([
                            v & 0xff,
                            (v >> 8) & 0xff,
                            (v >> 16) & 0xff,
                            (v >> 24) & 0xff,
                        ]),
                    )
                })
                .collect()
        }
        None => BTreeMap::new(),
    };
    let mut cells: BTreeMap<(i32, i32, i32), BTreeMap<i32, Vec<Vec<i32>>>> = BTreeMap::new();
    for row in parse(text) {
        let (head, _) = row.split_at(5);
        let [m, a, flag7e, _, y] = <[i32; 5]>::try_from(head.to_vec()).unwrap();
        cells
            .entry((m, a, flag7e))
            .or_default()
            .entry(y)
            .or_default()
            .push(row);
    }
    let mut checked = 0;
    for ((m, a, flag7e), by_y) in &cells {
        let mut mm3 = entries.get(&(*m, *a, *flag7e)).copied().unwrap_or([0; 4]);
        let uses_mm3 = build == KernelBuild::Game && *m == 0 && *flag7e == 1 && *a >= 256;
        for (y, pixels) in by_y {
            let mut pixels = pixels.clone();
            pixels.sort_by_key(|row| row[3]);
            let mut kernel = RowKernel::new(
                mode(*m),
                *a as i16,
                *flag7e == 1,
                ((*y * group_w + src_x) * 4) as usize,
                src_w as usize,
            )
            .with_build(build)
            .with_mm3(mm3);
            for row in &pixels {
                let px: Vec<u8> = row[5..13].iter().map(|v| *v as u8).collect();
                let want: Vec<u8> = row[13..17].iter().map(|v| *v as u8).collect();
                assert_eq!(
                    kernel.blend(
                        rgba(px[0..4].try_into().unwrap()),
                        rgba(px[4..8].try_into().unwrap())
                    ),
                    rgba(<[u8; 4]>::try_from(want).unwrap()),
                    "rows {row:?}"
                );
                checked += 1;
            }
            if uses_mm3 {
                mm3 = kernel.mm3();
            }
        }
    }
    assert_eq!(checked, 1200);
}
