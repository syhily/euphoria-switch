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
    assert!(x > 0.0 && x < 160.0 && y < 0.0 && y + h > 0.0);

    let (x_mid, y_mid, _, _) = overlay_viewport(arrow(), (1280, 720), (1024, 768), (512, 384));
    let (x_corner, y_corner, _, _) = overlay_viewport(arrow(), (1280, 720), (1024, 768), (1023, 767));
    assert!(x_corner > x_mid && y_corner > y_mid);
}

#[test]
fn cursor_hotspot_tracks_game_bottom_row_buttons_and_screen_edges() {
    use yu_host::viewport::pointer_origin;

    let hotspot = (4.0f32, 4.0f32);
    for &(cx, cy) in &[(0, 0), (512, 724), (900, 767), (1023, 767)] {
        let (x, y, _, _) = overlay_viewport(arrow(), (1280, 720), (1024, 768), (cx, cy));
        let (ox, oy) = pointer_origin(1280, 720, 1024, 768, (cx, cy));
        let scale = pointer_height(720, SWITCH_ARROW_BASE_HEIGHT) / 48.0;
        assert!(((x + hotspot.0 * scale) - ox).abs() < 1e-3);
        assert!(((y + hotspot.1 * scale) - oy).abs() < 1e-3);
    }

    let (_, bottom_row_y, _, _) = overlay_viewport(arrow(), (1280, 720), (1024, 768), (499, 724));
    let hot_y_at_button_row = bottom_row_y + hotspot.1 * (pointer_height(720, SWITCH_ARROW_BASE_HEIGHT) / 48.0);
    assert!((679.0..=680.0).contains(&hot_y_at_button_row));
}

#[test]
fn left_stick_pointer_uses_legacy_precise_start_and_cubic_speed_curve() {
    use yu_host::input::PointerMotion;
    use yu_host::input::pointer_velocity;

    let mut motion = PointerMotion::default();
    let first = motion.step((1.0, 0.0), 1.0 / 60.0).0;
    assert!(first <= 2.0, "initial motion stays precise for fine aiming: {first}");

    let mut motion = PointerMotion::default();
    for _ in 0..30 {
        motion.step((1.0, 0.0), 1.0 / 60.0);
    }
    let cruise = motion.step((1.0, 0.0), 1.0 / 60.0).0 * 60.0;
    assert!(cruise > 1200.0, "after 0.5s ramp reaches 1200 px/s cruise: {cruise}");

    let (slow, _) = pointer_velocity((0.3, 0.0), 1.0, 1.0);
    assert!(
        (slow - 32.4).abs() < 1e-3,
        "30% deflection gives slow micro-movement: {slow}"
    );
}
