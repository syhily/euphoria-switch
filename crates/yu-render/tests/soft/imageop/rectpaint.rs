use yu_gfx::ImageAction;
use yu_test_support::evidence;
use yu_test_support::soft::imageop::apply_rect_paint;
use yu_test_support::soft::imageop::apply_resize;
use yu_test_support::soft::texture::Texture;

use crate::imageop::support::tex;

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
    apply_rect_paint(&mut t, ImageAction::RectPaint3, 0xff00ff00, Some((1, 1, 2, 2))).unwrap();
    assert_eq!(t.pixel(0, 0), Some([0, 0, 0, 255]));
    assert_eq!(t.pixel(1, 1), Some([0, 255, 0, 255]));
    assert_eq!(t.pixel(2, 2), Some([0, 255, 0, 255]));
    assert_eq!(t.pixel(3, 3), Some([0, 0, 0, 255]));

    let mut t = tex(2, 2, [0, 0, 0, 255]);
    apply_rect_paint(&mut t, ImageAction::RectPaint3, 0xffff0000, Some((-5, -5, 99, 99))).unwrap();
    assert_eq!(t.pixel(0, 0), Some([255, 0, 0, 255]));
    assert_eq!(t.pixel(1, 1), Some([255, 0, 0, 255]));
}

#[test]
fn boundary_vectors_match_the_handlers() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::ints;
    use yu_test_support::evidence::nested_u8;

    let evidence = evidence!("render_boundary_vectors.flat.tsv");
    let pixels = |rgba: &[u8]| -> Vec<[u8; 4]> { rgba.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect() };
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
        assert_eq!(pixels(&t.rgba), expected(&format!("{key}.state.pixels")), "{key}");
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
            yu_gfx::SizeU32 { width: dw, height: dh },
            [0, 0, sw as i64 - 1, sh as i64 - 1],
            yu_gfx::surface::scale::ScaleProfile::Modern,
        );
        assert_eq!(out.len(), dw as usize * dh as usize * 4, "{key}");
        assert_eq!(pixels(&out), expected(&format!("{key}.state.pixels")), "{key}");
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
        apply_rect_paint(&mut t, action, set, Some((region[0], region[1], region[2], region[3]))).unwrap();
        let changed: Vec<i64> = t
            .rgba
            .chunks_exact(4)
            .zip(before.chunks_exact(4))
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(i, _)| i as i64)
            .collect();
        assert_eq!(changed, ints(get(&evidence, &format!("{key}.changed"))), "{key}");
    }
    for (key, angle) in [
        ("rotation_90_non_square", 90),
        ("rotation_180_non_square", 180),
        ("rotation_270_non_square", 270),
    ] {
        let src = ramp(2, 3);
        let out = yu_gfx::surface::rotation::rotated(&src, angle);
        assert_eq!((out.width, out.height), (2, 3), "{key}: the canvas size is kept");
        assert_eq!(pixels(&out.rgba), expected(&format!("{key}.state.pixels")), "{key}");
    }
}
