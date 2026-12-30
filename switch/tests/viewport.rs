#![allow(clippy::unwrap_used)]

use euphoria_switch::viewport::MAX_SCENE_ZOOM;
use euphoria_switch::viewport::PinchTracker;
use euphoria_switch::viewport::PinchZoom;
use euphoria_switch::viewport::TouchSession;
use euphoria_switch::viewport::Viewport;
use euphoria_switch::viewport::zoomed_viewport;

fn vp() -> Viewport {
    Viewport::new(1280, 720, 1024, 768)
}

#[test]
fn letterboxed_viewport_ignores_black_bars_and_maps_content_exactly() {
    let vp = Viewport::new(1280, 720, 1024, 768);
    assert_eq!(
        vp,
        Viewport {
            x: 160.0,
            y: 0.0,
            width: 960.0,
            height: 720.0
        }
    );

    assert_eq!(vp.screen_to_game(0.0, 360.0, 1024, 768), None);
    assert_eq!(vp.screen_to_game(159.9, 360.0, 1024, 768), None);
    assert_eq!(vp.screen_to_game(1120.0, 360.0, 1024, 768), None);
    assert_eq!(vp.screen_to_game(640.0, -1.0, 1024, 768), None);

    assert_eq!(vp.screen_to_game(160.0, 0.0, 1024, 768), Some((0, 0)));
    assert_eq!(vp.screen_to_game(640.0, 360.0, 1024, 768).map(|(x, _)| x), Some(512));
    assert_eq!(vp.screen_to_game(640.0, 360.0, 1024, 768).map(|(_, y)| y), Some(384));
}
#[test]
fn touch_starting_on_black_bar_never_clicks_even_after_dragging_in() {
    let mut t = TouchSession::default();
    let s1 = t.step(
        Some((10.0, 300.0)),
        false,
        (1024, 768),
        Viewport::new(1280, 720, 1024, 768),
    );
    assert_eq!((s1.cursor, s1.click, s1.release), (None, false, false));

    let s2 = t.step(
        Some((640.0, 360.0)),
        false,
        (1024, 768),
        Viewport::new(1280, 720, 1024, 768),
    );
    assert!(s2.cursor.is_some());
    assert!(!s2.click);

    let s3 = t.step(None, false, (1024, 768), Viewport::new(1280, 720, 1024, 768));
    assert!(!s3.release);
    let s4 = t.step(
        Some((640.0, 360.0)),
        false,
        (1024, 768),
        Viewport::new(1280, 720, 1024, 768),
    );
    assert!(s4.click);
}
#[test]
fn touch_dragging_onto_black_bar_releases_once_and_does_not_repress() {
    let mut t = TouchSession::default();
    assert!(
        t.step(
            Some((640.0, 360.0)),
            false,
            (1024, 768),
            Viewport::new(1280, 720, 1024, 768)
        )
        .click
    );

    let out = t.step(
        Some((5.0, 360.0)),
        false,
        (1024, 768),
        Viewport::new(1280, 720, 1024, 768),
    );
    assert!(out.release);
    assert!(!out.click);

    let back = t.step(
        Some((640.0, 360.0)),
        false,
        (1024, 768),
        Viewport::new(1280, 720, 1024, 768),
    );
    assert!(back.cursor.is_some());
    assert!(!back.click);

    let up = t.step(None, false, (1024, 768), Viewport::new(1280, 720, 1024, 768));
    assert!(!up.release);
    assert!(!t.reset());
}
#[test]
fn reset_during_active_touch_signals_one_release() {
    let mut t = TouchSession::default();
    assert!(
        t.step(
            Some((640.0, 360.0)),
            false,
            (1024, 768),
            Viewport::new(1280, 720, 1024, 768)
        )
        .click
    );
    assert!(t.reset());
    assert!(!t.reset());
}

#[test]
fn viewport_handles_tv_1080p_letterbox_and_pillarbox_and_ultrawide() {
    let tv = Viewport::new(1920, 1080, 1024, 768);
    assert_eq!(
        tv,
        Viewport {
            x: 240.0,
            y: 0.0,
            width: 1440.0,
            height: 1080.0
        }
    );
    assert_eq!(tv.screen_to_game(239.9, 540.0, 1024, 768), None);
    assert_eq!(tv.screen_to_game(1680.0, 540.0, 1024, 768), None);
    assert_eq!(tv.screen_to_game(240.0, 0.0, 1024, 768), Some((0, 0)));
    assert!(tv.screen_to_game(1679.9, 1079.9, 1024, 768).is_some());

    let pillar = Viewport::new(1024, 768, 1024, 768);
    assert_eq!(
        pillar,
        Viewport {
            x: 0.0,
            y: 0.0,
            width: 1024.0,
            height: 768.0
        }
    );
    assert_eq!(pillar.screen_to_game(1023.99, 767.99, 1024, 768), Some((1023, 767)));
    assert_eq!(pillar.screen_to_game(1024.0, 100.0, 1024, 768), None);

    let ultra = Viewport::new(2560, 1080, 1024, 768);
    assert_eq!(ultra.width, 1440.0);
    assert_eq!(ultra.height, 1080.0);
    assert_eq!(ultra.x, 560.0);
    assert_eq!(ultra.y, 0.0);

    let zero = Viewport::new(0, 0, 0, 0);
    assert!(zero.width >= 1.0 && zero.height >= 1.0);
    assert_eq!(zero.screen_to_game(0.0, 0.0, 0, 0), None);
}

#[test]
fn screen_to_game_handles_degenerate_game_dimension_of_one_pixel() {
    let vp = Viewport::new(1280, 720, 1024, 768);
    assert_eq!(vp.screen_to_game(640.0, 360.0, 1, 1), Some((0, 0)));
}

#[test]
fn touch_single_finger_click_and_release_cycle_is_exact_once() {
    let mut t = TouchSession::default();
    let s1 = t.step(
        Some((640.0, 360.0)),
        false,
        (1024, 768),
        Viewport::new(1280, 720, 1024, 768),
    );
    assert_eq!((s1.click, s1.release), (true, false));
    for _ in 0..120 {
        let hold = t.step(
            Some((645.0, 362.0)),
            false,
            (1024, 768),
            Viewport::new(1280, 720, 1024, 768),
        );
        assert_eq!((hold.click, hold.release), (false, false));
        assert!(hold.cursor.is_some());
    }
    let up = t.step(None, false, (1024, 768), Viewport::new(1280, 720, 1024, 768));
    assert_eq!((up.cursor, up.click, up.release), (None, false, true));
    let again = t.step(None, false, (1024, 768), Viewport::new(1280, 720, 1024, 768));
    assert_eq!((again.click, again.release), (false, false));
    assert!(!t.reset());
}

#[test]
fn touch_tap_in_black_bar_then_lift_then_tap_content_recovers_cleanly() {
    let mut t = TouchSession::default();
    assert!(
        !t.step(
            Some((0.0, 100.0)),
            false,
            (1024, 768),
            Viewport::new(1280, 720, 1024, 768)
        )
        .click
    );
    t.step(None, false, (1024, 768), Viewport::new(1280, 720, 1024, 768));
    let inside = t.step(
        Some((640.0, 360.0)),
        false,
        (1024, 768),
        Viewport::new(1280, 720, 1024, 768),
    );
    assert!(inside.click);
    assert!(inside.cursor.is_some());
}

#[test]
fn touch_reset_after_drag_release_does_not_double_release() {
    let mut t = TouchSession::default();
    t.step(
        Some((640.0, 360.0)),
        false,
        (1024, 768),
        Viewport::new(1280, 720, 1024, 768),
    );
    let out = t.step(
        Some((5.0, 360.0)),
        false,
        (1024, 768),
        Viewport::new(1280, 720, 1024, 768),
    );
    assert!(out.release);
    assert!(!t.reset());
    assert!(
        !t.step(None, false, (1024, 768), Viewport::new(1280, 720, 1024, 768))
            .release
    );
}

#[test]
fn fit_zoom_keeps_the_letterboxed_viewport_centered_and_ignores_pan() {
    let mut zoom = PinchZoom {
        scale: 1.0,
        pan_x: 300.0,
        pan_y: -50.0,
    };
    let vp = zoomed_viewport((1280, 720), (1024, 768), &mut zoom);
    assert_eq!(vp, Viewport::new(1280, 720, 1024, 768));
    assert_eq!(
        zoom,
        PinchZoom::FIT,
        "pan is discarded while the scene does not overflow"
    );
}

#[test]
fn zoomed_viewport_scales_about_center_and_clamps_pan_to_cover_the_output() {
    let mut zoom = PinchZoom {
        scale: 2.0,
        pan_x: 0.0,
        pan_y: 0.0,
    };
    let vp = zoomed_viewport((1280, 720), (1024, 768), &mut zoom);
    assert_eq!((vp.width, vp.height), (1920.0, 1440.0));
    assert_eq!(vp.x, -320.0);
    assert_eq!(vp.y, -360.0);
    assert_eq!(vp.screen_to_game(640.0, 360.0, 1024, 768), Some((512, 384)));

    zoom.pan_x = 10_000.0;
    zoom.pan_y = -10_000.0;
    let clamped = zoomed_viewport((1280, 720), (1024, 768), &mut zoom);
    assert_eq!((zoom.pan_x, zoom.pan_y), (320.0, -360.0));
    assert_eq!((clamped.x, clamped.y), (0.0, -720.0));
    assert_eq!(clamped.screen_to_game(640.0, 360.0, 1024, 768), Some((341, 575)));

    zoom.scale = 0.5;
    zoom.pan_x = f32::NAN;
    let fit = zoomed_viewport((1280, 720), (1024, 768), &mut zoom);
    assert_eq!(
        fit,
        Viewport::new(1280, 720, 1024, 768),
        "sub-fit zoom and NaN pan fall back to the fit rect"
    );
    assert_eq!(zoom.scale, 1.0);
}

#[test]
fn pinch_tracker_zooms_about_the_finger_centroid_and_pans_on_drag() {
    let mut zoom = PinchZoom::FIT;
    let mut pinch = PinchTracker::default();
    assert!(!pinch.is_active());

    assert!(!pinch.update(&mut zoom, (1280, 720), (1024, 768), (540.0, 360.0), (740.0, 360.0)));
    assert!(!pinch.update(&mut zoom, (1280, 720), (1024, 768), (540.0, 360.0), (740.0, 360.0)));
    assert_eq!(zoom.scale, 1.0, "no movement, no change");

    assert!(pinch.update(&mut zoom, (1280, 720), (1024, 768), (440.0, 360.0), (840.0, 360.0)));
    assert!(
        (zoom.scale - 2.0).abs() < 1e-6,
        "double the span doubles the zoom: {}",
        zoom.scale
    );
    let vp = zoomed_viewport((1280, 720), (1024, 768), &mut zoom);
    assert_eq!(
        (vp.x, vp.y),
        (-320.0, -360.0),
        "zoom about the screen-centered centroid stays centered"
    );
    assert_eq!(vp.screen_to_game(640.0, 360.0, 1024, 768), Some((512, 384)));

    assert!(pinch.update(&mut zoom, (1280, 720), (1024, 768), (540.0, 260.0), (940.0, 260.0)));
    let dragged = zoomed_viewport((1280, 720), (1024, 768), &mut zoom);
    assert_eq!(
        (dragged.x, dragged.y),
        (-220.0, -460.0),
        "a two-finger drag pans by the centroid delta"
    );
    assert_eq!(
        dragged.screen_to_game(740.0, 260.0, 1024, 768),
        Some((512, 384)),
        "the game point under the centroid follows the fingers"
    );

    assert!(pinch.update(&mut zoom, (1280, 720), (1024, 768), (739.0, 259.0), (741.0, 261.0)));
    assert_eq!(zoom.scale, 1.0, "pinching in collapses to the fit zoom");
    assert_eq!(zoom.pan_x, 0.0);
    assert_eq!(zoom.pan_y, 0.0);

    let mut wide = PinchZoom::FIT;
    let mut p2 = PinchTracker::default();
    p2.update(&mut wide, (1280, 720), (1024, 768), (400.0, 360.0), (880.0, 360.0));
    for i in 0..8 {
        p2.update(
            &mut wide,
            (1280, 720),
            (1024, 768),
            (400.0 - 100.0 * (i + 1) as f32, 360.0),
            (880.0 + 100.0 * (i + 1) as f32, 360.0),
        );
    }
    assert_eq!(wide.scale, MAX_SCENE_ZOOM);
    pinch.reset();
    assert!(!pinch.is_active());
}

#[test]
fn gesture_suppresses_clicks_until_every_finger_lifts() {
    let mut t = TouchSession::default();
    let s1 = t.step(Some((640.0, 360.0)), false, (1024, 768), vp());
    assert!(s1.click);

    let gesture = t.step(Some((640.0, 360.0)), true, (1024, 768), vp());
    assert_eq!(
        (gesture.cursor, gesture.click, gesture.release),
        (None, false, true),
        "second finger cancels the press"
    );

    let one_left = t.step(Some((640.0, 360.0)), true, (1024, 768), vp());
    assert_eq!(
        (one_left.cursor, one_left.click, one_left.release),
        (None, false, false)
    );

    let up = t.step(None, false, (1024, 768), vp());
    assert_eq!((up.click, up.release), (false, false));

    let again = t.step(Some((640.0, 360.0)), false, (1024, 768), vp());
    assert!(again.click, "a fresh tap after the gesture clicks again");
}

#[test]
fn zoomed_touch_mapping_round_trips_with_the_cursor_overlay_rect() {
    use euphoria_switch::cursor_overlay::CursorGeometry;
    use euphoria_switch::cursor_overlay::SWITCH_ARROW_BASE_HEIGHT;
    use euphoria_switch::cursor_overlay::overlay_viewport_in;

    let mut zoom = PinchZoom {
        scale: 2.0,
        pan_x: 320.0,
        pan_y: -360.0,
    };
    let vp = zoomed_viewport((1280, 720), (1024, 768), &mut zoom);
    let geometry = CursorGeometry {
        src_w: 46,
        src_h: 48,
        base_height: SWITCH_ARROW_BASE_HEIGHT,
        hotspot: (4.0, 4.0),
    };
    for (sx, sy) in [(0.0, 0.0), (640.0, 360.0), (1279.0, 719.0)] {
        let (gx, gy) = vp.screen_to_game(sx, sy, 1024, 768).unwrap();
        let (x, y, _, h) = overlay_viewport_in(geometry, (1280, 720), vp, (1024, 768), (gx as f32, gy as f32));
        let scale = h / 48.0;
        assert!((x + 4.0 * scale - sx).abs() < 1.5, "cursor hotspot {sx},{sy}");
        assert!((y + 4.0 * scale - sy).abs() < 1.5, "cursor hotspot {sx},{sy}");
    }
}
