#![allow(clippy::unwrap_used)]

use euphoria_switch::cursor_overlay::CursorGeometry;
use euphoria_switch::cursor_overlay::overlay_viewport;
use euphoria_switch::cursor_overlay::pointer_height;

fn arrow() -> CursorGeometry {
    CursorGeometry {
        src_w: 46,
        src_h: 48,
        base_height: 26.0,
        hotspot: (4.0, 4.0),
    }
}

#[test]
fn pointer_height_scales_with_output_and_clamps_between_20_and_34() {
    assert!((pointer_height(720, 26.0) - 26.0).abs() < 1e-4);
    assert_eq!(pointer_height(400, 26.0), 20.0);
    assert_eq!(pointer_height(2000, 26.0), 34.0);
    assert!((pointer_height(1080, 30.0) - 34.0).abs() < 1e-4);
}

#[test]
fn pointer_quad_keeps_aspect_ratio_and_tracks_cursor_origin() {
    let (x, y, w, h) = overlay_viewport(arrow(), (1280, 720), (1024, 768), (0, 0));
    assert!(h > 20.0 && h <= 26.0);
    assert!((w / h - 46.0 / 48.0).abs() < 1e-4);
    assert!(x > 0.0 && x < 160.0 && y.abs() < 1e-4);

    let (x_mid, y_mid, _, _) = overlay_viewport(arrow(), (1280, 720), (1024, 768), (512, 384));
    let (x_corner, y_corner, _, _) = overlay_viewport(arrow(), (1280, 720), (1024, 768), (1023, 767));
    assert!(x_corner > x_mid && y_corner > y_mid);
}

#[test]
fn cursor_out_of_bounds_is_clamped_inside_output_rect() {
    let (x, y, _, h) = overlay_viewport(arrow(), (1280, 720), (1024, 768), (100000, 100000));
    assert!(x + h < 1280.0 + 20.0 && x >= 0.0);
    assert!((0.0..=720.0 - 19.0).contains(&y));
}
