use yu_gfx::BlendMode;
use yu_gfx::FilterMode;
use yu_gfx::surface::composite::blend_pixel;
use yu_gfx::surface::kernels::RowKernel;
use yu_render::core::Surface;
use yu_test_support::evidence;
use yu_test_support::repo_str;
use yu_test_support::soft::render::DirectNormalDraw;
use yu_test_support::soft::render::DrawImageStyle;
use yu_test_support::soft::render::ImageRef;
use yu_test_support::soft::render::draw_direct_normal;
use yu_test_support::soft::render::draw_image;

#[test]
fn blend_normal_uses_source_alpha_squared_for_alpha_channel() {
    let out = blend_pixel([0, 0, 0, 255], [255, 255, 255, 255], 128, 128, BlendMode::Normal);
    assert_eq!(out, [128, 128, 128, 191]);
    let over_transparent = blend_pixel([0, 0, 0, 0], [255, 255, 255, 255], 128, 128, BlendMode::Normal);
    assert_eq!(over_transparent, [128, 128, 128, 64]);
}

#[test]
fn direct_normal_matches_row_kernel() {
    for value in [0, 1, 127, 128, 254, 255] {
        for layer_a in [0i16, 1, 127, 128, 254, 255, 256] {
            for pixel_alpha in [false, true] {
                let src = [value, 255 - value, value / 2, value];
                let dst = [255 - value, value, 200, 255 - value];
                let mut surface = Surface::new(1, 1, dst);
                draw_direct_normal(
                    &mut surface,
                    ImageRef {
                        width: 1,
                        height: 1,
                        rgba: &src,
                    },
                    DirectNormalDraw {
                        left: 0,
                        top: 0,
                        layer_a,
                        pixel_alpha,
                        clip: (0, 0, 1, 1),
                    },
                    yu_test_support::soft::render::FlipMode::None,
                );
                let mut kernel = RowKernel::new(BlendMode::Normal, layer_a, pixel_alpha, 0, 1);
                assert_eq!(surface.rgba, kernel.blend(dst, src), "A={layer_a}");
            }
        }
    }
}

#[test]
fn blend_add_and_subtract() {
    assert_eq!(
        blend_pixel([10, 20, 30, 255], [100, 100, 100, 255], 128, 128, BlendMode::Add),
        [60, 70, 80, 255]
    );
    assert_eq!(
        blend_pixel(
            [100, 100, 100, 255],
            [200, 200, 200, 255],
            128,
            128,
            BlendMode::Subtract
        ),
        [61, 61, 61, 127]
    );
}

#[test]
fn blend_multiply_screen_lighten_darken_exclusion_opaque() {
    let dst = [100, 150, 200, 255];
    let src = [200, 100, 50, 255];
    assert_eq!(blend_pixel(dst, src, 255, 255, BlendMode::Multiply), [78, 59, 39, 255]);
    assert_eq!(blend_pixel(dst, src, 255, 255, BlendMode::Screen), [222, 191, 211, 255]);
    assert_eq!(
        blend_pixel(dst, src, 255, 255, BlendMode::Lighten),
        [200, 150, 200, 255]
    );
    assert_eq!(blend_pixel(dst, src, 255, 255, BlendMode::Darken), [100, 100, 50, 255]);
    assert_eq!(
        blend_pixel(dst, src, 255, 255, BlendMode::Exclusion),
        [143, 132, 172, 0]
    );
}

#[test]
fn draw_image_matches_game_build_compositor_grid() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::ints;

    let text = repo_str!("/reverse/evidence/cpu_blend_grid_game.tsv");
    let mm3 = evidence!("cpu_blend_mm3_game.flat.tsv");
    let entries = ints(get(&mm3, "grid"));
    let mut checked = 0;
    let mut seeded = 0;
    let mut enters_kernel = 0;
    for (line, entry) in text
        .lines()
        .skip(1)
        .filter(|line| !line.is_empty())
        .zip(entries.chunks(7))
    {
        let row: Vec<i32> = line.split('\t').map(|v| v.parse().unwrap()).collect();
        assert_eq!(row.len(), 22, "ten cell columns + three more output pixels");
        let [m, dst, src, a, sa, flag7e] = <[i32; 6]>::try_from(row[..6].to_vec()).unwrap();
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
        let mode = BlendMode::from_code(i64::from(m)).unwrap();
        let pixel_alpha = flag7e == 1;
        assert_eq!(
            entry[6] >= 0,
            m == 0 && pixel_alpha && a >= 256,
            "only those cells enter 0x4020f8"
        );
        enters_kernel += usize::from(entry[6] > 0);
        let mut surface = Surface::new(2, 2, [dst as u8, dst as u8, dst as u8, 255]);
        let source = [src as u8, src as u8, src as u8, sa as u8].repeat(4);
        draw_image(
            &mut surface,
            ImageRef {
                width: 2,
                height: 2,
                rgba: &source,
            },
            DrawImageStyle {
                x: 0.0,
                y: 0.0,
                dest_width: 2.0,
                dest_height: 2.0,
                layer_a: a as i16,
                blend: mode,
                filter: FilterMode::Point,
                pixel_alpha,
            },
            None,
        );
        let recorded = |from: usize| -> [u8; 4] {
            [
                row[from] as u8,
                row[from + 1] as u8,
                row[from + 2] as u8,
                row[from + 3] as u8,
            ]
        };
        for (x, y, from) in [(1, 0, 10), (0, 1, 14), (1, 1, 18)] {
            assert_eq!(surface.pixel(x, y).unwrap(), recorded(from), "grid {line} at ({x},{y})");
        }
        let first = surface.pixel(0, 0).unwrap();
        if entry[6] > 0 {
            let v = entry[6] as u32;
            let mut carry = [v & 0xff, (v >> 8) & 0xff, (v >> 16) & 0xff, (v >> 24) & 0xff];
            let model = yu_gfx::surface::kernels::blend(yu_gfx::surface::kernels::BlendParams {
                dst: [dst as u8, dst as u8, dst as u8, 255],
                src: [src as u8, src as u8, src as u8, sa as u8],
                mode,
                layer_a: a,
                pixel_alpha,
                path: yu_gfx::surface::kernels::KernelPath::Mmx,
                carry: &mut carry,
                build: yu_gfx::surface::kernels::KernelBuild::Game,
            });
            assert_eq!(model, recorded(6), "seeded first pixel {line}");
            seeded += 1;
        } else {
            assert_eq!(first, recorded(6), "grid {line} at (0,0)");
        }
        checked += 1;
    }
    assert_eq!(checked, 23040);
    assert_eq!(seeded, enters_kernel);
}

#[test]
fn game_build_compositor_vectors_diff_report_matches_the_evidence() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;

    let sdk = evidence!("render_compositor_vectors.flat.tsv");
    let game = evidence!("render_compositor_vectors_game.flat.tsv");
    let report = evidence!("render_compositor_vectors_game_diff.flat.tsv");
    assert_eq!(sdk.len(), game.len(), "same leaves in both runs");
    for case in [
        "r1_z_order_and_reinsert",
        "r1_visibility_and_occluder",
        "r1_r2_nested_group_and_flag7e",
        "r2_coords_clipping_and_subdirty",
        "r2_normal_file_sx_sy",
        "r2_cpu_blend_modes",
        "r2_mask_transition_tid_ta",
        "r7_odd_and_1d_surfaces",
        "r2_mask_kernel_notes",
        "r2_cg_tid_ta_mask_pixels",
    ] {
        let prefix = format!("{case}.");
        let mut different = 0;
        for (path, value) in &sdk {
            if !path.starts_with(&prefix) {
                continue;
            }
            let got = get(&game, path);
            if got != value {
                let single_pixel = value.starts_with('[')
                    && !value.starts_with("[[")
                    && value.matches(',').count() == 3
                    && got.matches(',').count() == 3;
                let pixel_row = path.ends_with(".pixels")
                    && value.starts_with("[[")
                    && got.starts_with("[[")
                    && value.matches(',').count() == got.matches(',').count();
                assert!(
                    single_pixel || pixel_row,
                    "only 4-channel pixels differ: {path} {value} -> {got}"
                );
                different += 1;
            }
        }
        assert_eq!(
            get(&report, &format!("{case}.identical")) == "true",
            different == 0,
            "{case}"
        );
        assert_eq!(
            int(get(&report, &format!("{case}.different_leaves"))),
            different,
            "{case}"
        );
    }
}
