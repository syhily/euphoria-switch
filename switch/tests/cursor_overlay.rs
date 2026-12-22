#![allow(clippy::unwrap_used)]

use euphoria_switch::cursor_overlay::CursorGeometry;
use euphoria_switch::cursor_overlay::SWITCH_ARROW_BASE_HEIGHT;
use euphoria_switch::cursor_overlay::overlay_viewport;
use euphoria_switch::cursor_overlay::pointer_height;

fn arrow() -> CursorGeometry {
    CursorGeometry {
        src_w: 46,
        src_h: 48,
        base_height: SWITCH_ARROW_BASE_HEIGHT,
        hotspot: (4.0, 4.0),
    }
}

#[test]
fn pointer_height_scales_with_output_and_clamps_between_20_and_56() {
    assert!((pointer_height(720, 44.0) - 44.0).abs() < 1e-4);
    assert_eq!(pointer_height(240, 44.0), 20.0);
    assert_eq!(pointer_height(2000, 44.0), 56.0);
    assert!((pointer_height(1080, 44.0) - 56.0).abs() < 1e-4);
}

#[test]
fn switch_arrow_base_height_is_larger_than_legacy_small_pointer() {
    assert!((SWITCH_ARROW_BASE_HEIGHT - 44.0).abs() < 1e-4);
    assert!((pointer_height(720, SWITCH_ARROW_BASE_HEIGHT) - SWITCH_ARROW_BASE_HEIGHT).abs() < 1e-4);
}

#[test]
fn pointer_quad_keeps_aspect_ratio_and_tracks_cursor_origin() {
    let (x, y, w, h) = overlay_viewport(arrow(), (1280, 720), (1024, 768), (0, 0));
    assert!((h - SWITCH_ARROW_BASE_HEIGHT).abs() < 1e-4);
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

#[test]
fn switch_pointer_motion_responds_immediately_without_dead_start() {
    use euphoria_switch::display_flow::SwitchPointerMotion;

    let mut motion = SwitchPointerMotion::default();
    let first = motion.step((1.0, 0.0), 1.0 / 50.0).0;
    assert!(
        first > 10.0,
        "full stick moves noticeably on the very first frame: {first}"
    );

    let mut motion = SwitchPointerMotion::default();
    for _ in 0..50 {
        motion.step((1.0, 0.0), 1.0 / 50.0);
    }
    let steady = motion.step((1.0, 0.0), 1.0 / 50.0).0 * 50.0;
    assert!((steady - 1500.0).abs() < 1e-3);

    let (light, _) = euphoria_switch::display_flow::pointer_switch_velocity((0.3, 0.0), 1.0, 1.0);
    assert!(
        light > 200.0,
        "30% deflection must give useful micro-movement speed: {light}"
    );
}
