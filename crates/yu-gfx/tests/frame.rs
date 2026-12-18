use yu_gfx::frame::*;
use yu_gfx::layer::ImageFormat;

#[test]
fn v500_probe_order_maps_code_five_to_ydg() {
    let order = probe_order_from_codes_v500(&[5, 1, 2, 6, 7, 8, 9, 3]);
    assert_eq!(order[0], ImageFormat::Ydg);
    assert_eq!(order[1], ImageFormat::Bmp);
    assert_eq!(order[2], ImageFormat::Png);
    assert_eq!(order[3], ImageFormat::Webp);
    assert_eq!(order[7], ImageFormat::Jpg);
    let legacy = probe_order_from_codes(&[1, 2, 5, 0, 0, 0, 0, 0]);
    assert_eq!(
        legacy,
        vec![ImageFormat::Png, ImageFormat::Bmp, ImageFormat::Psb]
    );
}

#[test]
fn output_comparison_ignores_only_the_frame_number() {
    let first = CompositorFrame::new(1, Viewport::new(1024, 768));
    let mut next = first.clone();
    next.frame = 2;
    assert!(first.same_output(&next));
    next.dx_mode = 1;
    assert!(!first.same_output(&next));
}

#[test]
fn image_format_tables_match_shared_extension_table() {
    for code in 1..=9u8 {
        assert_eq!(
            ImageFormat::from_code_v500(code).extension(),
            yu_format::image_ext::extension(code, true),
            "v500 code {code}"
        );
    }
    for code in 1..=5u8 {
        assert_eq!(
            ImageFormat::from_code(code).extension(),
            yu_format::image_ext::extension(code, false),
            "legacy code {code}"
        );
    }
}
