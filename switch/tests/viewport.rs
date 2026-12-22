#![allow(clippy::unwrap_used)]

use euphoria_switch::viewport::TouchSession;
use euphoria_switch::viewport::Viewport;

#[test]
fn letterboxed_viewport_ignores_black_bars_and_maps_content_exactly() {
    let vp = Viewport::new(1280, 720, 1024, 768);
    assert_eq!(
        vp,
        Viewport {
            x: 160,
            y: 0,
            width: 960,
            height: 720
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
    let s1 = t.step(Some((10.0, 300.0)), (1280, 720), (1024, 768));
    assert_eq!((s1.cursor, s1.click, s1.release), (None, false, false));

    let s2 = t.step(Some((640.0, 360.0)), (1280, 720), (1024, 768));
    assert!(s2.cursor.is_some());
    assert!(!s2.click);

    let s3 = t.step(None, (1280, 720), (1024, 768));
    assert!(!s3.release);
    let s4 = t.step(Some((640.0, 360.0)), (1280, 720), (1024, 768));
    assert!(s4.click);
}
#[test]
fn touch_dragging_onto_black_bar_releases_once_and_does_not_repress() {
    let mut t = TouchSession::default();
    assert!(t.step(Some((640.0, 360.0)), (1280, 720), (1024, 768)).click);

    let out = t.step(Some((5.0, 360.0)), (1280, 720), (1024, 768));
    assert!(out.release);
    assert!(!out.click);

    let back = t.step(Some((640.0, 360.0)), (1280, 720), (1024, 768));
    assert!(back.cursor.is_some());
    assert!(!back.click);

    let up = t.step(None, (1280, 720), (1024, 768));
    assert!(!up.release);
    assert!(!t.reset());
}
#[test]
fn reset_during_active_touch_signals_one_release() {
    let mut t = TouchSession::default();
    assert!(t.step(Some((640.0, 360.0)), (1280, 720), (1024, 768)).click);
    assert!(t.reset());
    assert!(!t.reset());
}

#[test]
fn viewport_handles_tv_1080p_letterbox_and_pillarbox_and_ultrawide() {
    let tv = Viewport::new(1920, 1080, 1024, 768);
    assert_eq!(
        tv,
        Viewport {
            x: 240,
            y: 0,
            width: 1440,
            height: 1080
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
            x: 0,
            y: 0,
            width: 1024,
            height: 768
        }
    );
    assert_eq!(pillar.screen_to_game(1023.99, 767.99, 1024, 768), Some((1023, 767)));
    assert_eq!(pillar.screen_to_game(1024.0, 100.0, 1024, 768), None);

    let ultra = Viewport::new(2560, 1080, 1024, 768);
    assert_eq!(ultra.width, 1440);
    assert_eq!(ultra.height, 1080);
    assert_eq!(ultra.x, (2560 - 1440) / 2);
    assert_eq!(ultra.y, 0);

    let zero = Viewport::new(0, 0, 0, 0);
    assert!(zero.width >= 1 && zero.height >= 1);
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
    let s1 = t.step(Some((640.0, 360.0)), (1280, 720), (1024, 768));
    assert_eq!((s1.click, s1.release), (true, false));
    for _ in 0..120 {
        let hold = t.step(Some((645.0, 362.0)), (1280, 720), (1024, 768));
        assert_eq!((hold.click, hold.release), (false, false));
        assert!(hold.cursor.is_some());
    }
    let up = t.step(None, (1280, 720), (1024, 768));
    assert_eq!((up.cursor, up.click, up.release), (None, false, true));
    let again = t.step(None, (1280, 720), (1024, 768));
    assert_eq!((again.click, again.release), (false, false));
    assert!(!t.reset());
}

#[test]
fn touch_tap_in_black_bar_then_lift_then_tap_content_recovers_cleanly() {
    let mut t = TouchSession::default();
    assert!(!t.step(Some((0.0, 100.0)), (1280, 720), (1024, 768)).click);
    t.step(None, (1280, 720), (1024, 768));
    let inside = t.step(Some((640.0, 360.0)), (1280, 720), (1024, 768));
    assert!(inside.click);
    assert!(inside.cursor.is_some());
}

#[test]
fn touch_reset_after_drag_release_does_not_double_release() {
    let mut t = TouchSession::default();
    t.step(Some((640.0, 360.0)), (1280, 720), (1024, 768));
    let out = t.step(Some((5.0, 360.0)), (1280, 720), (1024, 768));
    assert!(out.release);
    assert!(!t.reset());
    assert!(!t.step(None, (1280, 720), (1024, 768)).release);
}
