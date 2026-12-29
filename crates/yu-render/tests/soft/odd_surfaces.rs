use std::collections::BTreeMap;

use yu_gfx::BlendMode;
use yu_gfx::FilterMode;
use yu_gfx::surface::composite::blend_pixel;
use yu_gfx::surface::composite::blend_pixel_shader;
use yu_gfx::surface::composite::layer_alpha;
use yu_render::core::Surface;
use yu_render::core::blit;
use yu_test_support::evidence;
use yu_test_support::repo_str;
use yu_test_support::soft::render::DrawImageStyle;
use yu_test_support::soft::render::ImageRef;
use yu_test_support::soft::render::draw_image;
use yu_test_support::soft::render::sample;
use yu_test_support::soft::texture::Texture;

#[test]
fn odd_and_1d_surfaces_match_game_build_compositor_vectors() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::nested_u8;

    let evidence = evidence!("render_compositor_vectors_game.flat.tsv");
    for key in ["1x1", "1x3", "3x1", "3x3"] {
        let base = format!("r7_odd_and_1d_surfaces.{key}");
        let (w, h): (u32, u32) = {
            let (a, b) = key.split_once('x').unwrap();
            (a.parse().unwrap(), b.parse().unwrap())
        };
        let count = yu_test_support::evidence::int(get(&evidence, &format!("{base}.count")));
        let pixel0 = nested_u8(get(&evidence, &format!("{base}.pixel0")));
        let last = nested_u8(get(&evidence, &format!("{base}.pixel_last")));
        let mut dst = Surface::new(w, h, [0, 0, 0, 0]);
        let source = [110u8, 120, 130, 128].repeat(count as usize);
        draw_image(
            &mut dst,
            ImageRef {
                width: w,
                height: h,
                rgba: &[10u8, 20, 30, 255].repeat(count as usize),
            },
            DrawImageStyle {
                x: 0.0,
                y: 0.0,
                dest_width: f64::from(w),
                dest_height: f64::from(h),
                layer_a: 256,
                blend: BlendMode::Normal,
                filter: FilterMode::Point,
                pixel_alpha: false,
            },
            None,
        );
        draw_image(
            &mut dst,
            ImageRef {
                width: w,
                height: h,
                rgba: &source,
            },
            DrawImageStyle {
                x: 0.0,
                y: 0.0,
                dest_width: f64::from(w),
                dest_height: f64::from(h),
                layer_a: 256,
                blend: BlendMode::Normal,
                filter: FilterMode::Point,
                pixel_alpha: true,
            },
            None,
        );
        assert_eq!(&dst.rgba[..4], &pixel0[..], "{key} pixel 0");
        assert_eq!(&dst.rgba[dst.rgba.len() - 4..], &last[..], "{key} last pixel");
    }
}

#[test]
fn draw_image_matches_game_build_compositor_rows() {
    let text = repo_str!("/reverse/evidence/cpu_blend_rows_game.tsv");
    let meta = repo_str!("/reverse/evidence/cpu_blend_rows_game.json");
    assert!(meta.contains("\"group\":[7,5]") && meta.contains("\"src\":[5,4,1,1]"));
    let mut cells: BTreeMap<(i32, i32, i32), Vec<Vec<i32>>> = BTreeMap::new();
    for line in text.lines().skip(1).filter(|line| !line.is_empty()) {
        let row: Vec<i32> = line.split('\t').map(|v| v.parse().unwrap()).collect();
        cells.entry((row[0], row[1], row[2])).or_default().push(row);
    }
    let mut checked = 0;
    for ((m, a, flag7e), rows) in &cells {
        let mode = BlendMode::from_code(i64::from(*m)).unwrap();
        let mut dst = Surface::new(7, 5, [0, 0, 0, 0]);
        let mut source = vec![0u8; 5 * 4 * 4];
        for row in rows {
            let (x, y) = (row[3] as u32, row[4] as u32);
            let swap = |v: &[i32]| [v[2] as u8, v[1] as u8, v[0] as u8, v[3] as u8];
            let d = swap(&row[5..9]);
            let s = swap(&row[9..13]);
            let idx = (((y * 7 + x) * 4) as usize)..(((y * 7 + x) * 4 + 4) as usize);
            dst.rgba[idx].copy_from_slice(&d);
            let sidx = (((y - 1) * 5 + (x - 1)) * 4) as usize..(((y - 1) * 5 + (x - 1)) * 4 + 4) as usize;
            source[sidx].copy_from_slice(&s);
        }
        draw_image(
            &mut dst,
            ImageRef {
                width: 5,
                height: 4,
                rgba: &source,
            },
            DrawImageStyle {
                x: 1.0,
                y: 1.0,
                dest_width: 5.0,
                dest_height: 4.0,
                layer_a: *a as i16,
                blend: mode,
                filter: FilterMode::Point,
                pixel_alpha: *flag7e == 1,
            },
            None,
        );
        for row in rows {
            let (x, y) = (row[3] as u32, row[4] as u32);
            let want = [row[15] as u8, row[14] as u8, row[13] as u8, row[16] as u8];
            assert_eq!(dst.pixel(x, y).unwrap(), want, "rows {row:?}");
            checked += 1;
        }
    }
    assert_eq!(checked, 1200);
}

#[test]
fn blend_screen_keeps_the_gpu_fixed_function_contract() {
    let dst = [100, 150, 200, 255];
    assert_eq!(
        blend_pixel(dst, [255, 255, 255, 0], 255, 0, BlendMode::Screen),
        dst,
        "a lit quad with texture alpha=0 must not change the screen"
    );

    assert_eq!(
        blend_pixel(dst, [255, 255, 255, 128], 255, 128, BlendMode::Screen),
        [178, 203, 228, 255]
    );

    assert_eq!(
        blend_pixel([0, 0, 0, 0], [255, 255, 255, 255], 128, 128, BlendMode::Screen),
        [128, 128, 128, 128]
    );
    assert_eq!(
        blend_pixel(dst, [80, 120, 200, 255], 128, 128, BlendMode::Screen)[..3],
        [124, 175, 222]
    );
    assert_eq!(
        blend_pixel(dst, [80, 120, 200, 128], 128, 64, BlendMode::Screen)[..3],
        [112, 162, 211]
    );
}

#[test]
fn blend_multiply_and_exclusion_keep_the_gpu_fixed_function_contract() {
    assert_eq!(
        blend_pixel(
            [100, 100, 100, 255],
            [200, 200, 200, 255],
            128,
            128,
            BlendMode::Multiply
        ),
        [89, 89, 89, 128]
    );
    let dst = [100, 150, 200, 255];
    assert_eq!(
        blend_pixel(dst, [80, 120, 200, 255], 128, 128, BlendMode::Multiply)[..3],
        [65, 110, 178]
    );
    assert_eq!(
        blend_pixel(dst, [80, 120, 200, 128], 255, 128, BlendMode::Exclusion)[..3],
        [109, 139, 143]
    );
    assert_eq!(
        blend_pixel(dst, [80, 120, 200, 128], 128, 64, BlendMode::Exclusion)[..3],
        [104, 145, 172]
    );
}

#[test]
fn alpha_clamps_to_255() {
    assert_eq!(layer_alpha(256), 255);
    assert_eq!(layer_alpha(-3), 0);
    assert_eq!(layer_alpha(128), 128);
}

#[test]
fn point_sample_uses_pixel_centers() {
    let tex = Texture {
        width: 2,
        height: 1,
        rgba: vec![255, 0, 0, 255, 0, 255, 0, 255],
    };
    let image = ImageRef::from_texture(&tex);
    let sampled: Vec<u8> = (0..3)
        .map(|dx| sample(image, dx, 0, 3, 1, FilterMode::Point)[1])
        .collect();
    assert_eq!(sampled, vec![0, 255, 255]);
}

#[test]
fn copy_region_blit_places_crop_at_origin() {
    let src = Surface {
        width: 4,
        height: 2,
        rgba: vec![
            1, 0, 0, 255, 1, 0, 0, 255, 2, 0, 0, 255, 2, 0, 0, 255, 1, 0, 0, 255, 1, 0, 0, 255, 2, 0, 0, 255, 2, 0, 0,
            255,
        ],
    };
    let mut dst = Surface::new(4, 2, [0, 0, 0, 0]);
    blit(&src, &mut dst, 2, 0, 3, 1);
    assert_eq!(dst.pixel(0, 0), Some([2, 0, 0, 255]));
    assert_eq!(dst.pixel(1, 0), Some([2, 0, 0, 255]));
    assert_eq!(dst.pixel(2, 0), Some([0, 0, 0, 0]));
}

#[test]
fn shader_transition_bypasses_fixed_stage_reduction() {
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
    assert_eq!(
        blend_pixel_shader([100, 100, 100, 255], [200, 200, 200, 255], 128, BlendMode::Subtract),
        [22, 22, 22, 127]
    );
}
