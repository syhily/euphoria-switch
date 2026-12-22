#![allow(clippy::unwrap_used)]

use yu_gfx::frame::CompositorFrame;
use yu_gfx::frame::Viewport;
use yu_gfx::frame::probe_order_from_codes;
use yu_gfx::layer::ImageFormat;

#[test]
fn probe_order_maps_474_codes() {
    let order = probe_order_from_codes(&[1, 2, 5, 0, 0, 0, 0, 0]);
    assert_eq!(order, vec![ImageFormat::Png, ImageFormat::Bmp, ImageFormat::Psb]);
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
    for code in 1..=5u8 {
        assert_eq!(
            ImageFormat::from_code(code).extension(),
            yu_format::image::ext::extension(code)
        );
    }
}
