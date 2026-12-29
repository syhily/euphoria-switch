use std::time::Duration;

use euphoria_switch::app_flow::FRAME_INTERVAL;
use euphoria_switch::app_flow::next_frame_delay;
use euphoria_switch::cursor_overlay::SWITCH_ARROW_BASE_HEIGHT;
use euphoria_switch::cursor_overlay::overlay_viewport;
use euphoria_switch::cursor_overlay::overlay_viewport_subpixel;
use euphoria_switch::gamepad::HidAnalogStickState;
use euphoria_switch::gamepad::axis_events;
use euphoria_switch::pointer::ENTER_DEADZONE;
use euphoria_switch::pointer::MAX_DT;
use euphoria_switch::pointer::MAX_SPEED;
use euphoria_switch::pointer::OUTER_SATURATION;
use euphoria_switch::pointer::RELEASE_DEADZONE;
use euphoria_switch::pointer::StickPointer;

const DT: f32 = 1.0 / 60.0;

#[test]
fn radial_deadzone_with_hysteresis_avoids_edge_chatter() {
    let mut pointer = StickPointer::default();
    let below_enter = (ENTER_DEADZONE * 0.95, 0.0);
    assert_eq!(pointer.step(below_enter, DT), (0.0, 0.0));

    let diagonal = (0.10f32, 0.10f32);
    assert!(diagonal.0.hypot(diagonal.1) > ENTER_DEADZONE);
    let (dx, dy) = pointer.step(diagonal, DT);
    assert!(dx > 0.0 && dy > 0.0);
    assert!((dx - dy).abs() < 1e-4, "diagonal input must keep 45 degree direction");

    let between = ((ENTER_DEADZONE + RELEASE_DEADZONE) * 0.5, 0.0);
    assert_ne!(
        pointer.step(between, DT),
        (0.0, 0.0),
        "hysteresis keeps motion alive above release threshold"
    );
    assert_eq!(pointer.step((RELEASE_DEADZONE * 0.5, 0.0), DT), (0.0, 0.0));
    assert_eq!(
        pointer.step((0.12, 0.0), DT),
        (0.0, 0.0),
        "after stopping stick must exceed enter threshold again"
    );
}

#[test]
fn speed_curve_is_monotonic_immediate_and_has_no_hold_ramp() {
    let mut motion = StickPointer::default();
    let first_full = motion.step((1.0, 0.0), DT).0;
    for _ in 0..60 {
        motion.step((1.0, 0.0), DT);
    }
    let steady_full = motion.step((1.0, 0.0), DT).0;
    assert!(
        (first_full - steady_full).abs() < 1e-4,
        "full speed must apply on the very first frame"
    );
    assert!((steady_full / DT - MAX_SPEED).abs() < 1.0);

    let mags = [0.15, 0.2, 0.3, 0.45, 0.6, 0.8, 1.0];
    let mut speeds = Vec::new();
    for m in mags {
        let mut p = StickPointer::default();
        let d = p.step((m, 0.0), DT).0;
        assert!(d > 0.0);
        speeds.push(d / DT);
    }
    assert!(
        speeds.windows(2).all(|w| w[0] < w[1]),
        "speed must be strictly monotonic: {speeds:?}"
    );
    assert!(
        speeds[0] < 90.0,
        "just above deadzone must be slow for pixel targeting: {}",
        speeds[0]
    );
    assert!(
        speeds[2] < 220.0,
        "30% stick deflection must stay gentle near icons: {}",
        speeds[2]
    );

    let mut p = StickPointer::default();
    let beyond_outer = p.step((0.98, 0.0), DT).0;
    let mut p2 = StickPointer::default();
    let at_outer = p2.step((OUTER_SATURATION, 0.0), DT).0;
    assert!((beyond_outer - at_outer).abs() < 1e-5);
}

#[test]
fn stall_dt_is_clamped_and_non_finite_input_resets() {
    let mut p = StickPointer::default();
    let long_frame = p.step((1.0, 0.0), 2.0).0;
    assert!(long_frame <= MAX_SPEED * MAX_DT + 1e-3);
    assert_eq!(p.step((f32::NAN, 0.0), DT), (0.0, 0.0));
    assert_eq!(
        p.step((0.11, 0.0), DT),
        (0.0, 0.0),
        "non-finite sample resets active hysteresis"
    );
}

#[test]
fn subpixel_overlay_moves_smoothly_while_engine_receives_integer_coordinates() {
    use yu_host::input::advance_pointer_axis;

    let mut motion = StickPointer::default();
    let mut x = 400i64;
    let mut cx = 0.0f32;
    let mut previous_float = x as f32;
    let mut saw_fractional = false;
    for _ in 0..90 {
        let (dx, _) = motion.step((0.17, 0.0), DT);
        let nx = advance_pointer_axis(x, cx, dx, 1023);
        x = nx.0;
        cx = nx.1;
        let overlay_x = x as f32 + cx;
        assert!(overlay_x >= previous_float);
        assert!(
            overlay_x - previous_float <= 1.5,
            "gentle aim must never jump whole multiple pixels"
        );
        if (overlay_x.fract()).abs() > 1e-4 {
            saw_fractional = true;
        }
        previous_float = overlay_x;
    }
    assert!(saw_fractional);

    let geometry = euphoria_switch::cursor_overlay::CursorGeometry {
        src_w: 48,
        src_h: 48,
        base_height: SWITCH_ARROW_BASE_HEIGHT,
        hotspot: (4.0, 2.0),
    };
    let a = overlay_viewport(geometry, (1280, 720), (1024, 768), (500, 300));
    let b = overlay_viewport_subpixel(geometry, (1280, 720), (1024, 768), (500.0, 300.0));
    for (u, v) in [a.0 - b.0, a.1 - b.1, a.2 - b.2, a.3 - b.3]
        .into_iter()
        .zip([0.0f32; 4])
    {
        let _ = v;
        let u = u.abs();
        assert!(u < 1e-3);
    }
}

#[test]
fn axis_noise_floor_feeds_radial_pointer_deadzone_continuously() {
    let below = axis_events(&[HidAnalogStickState { x: 3200, y: 0 }, HidAnalogStickState::default()]);
    let mut p = StickPointer::default();
    assert_eq!(p.step((below[0].1, below[1].1), DT), (0.0, 0.0));

    let above = axis_events(&[HidAnalogStickState { x: 4800, y: 0 }, HidAnalogStickState::default()]);
    let mut p2 = StickPointer::default();
    let step = p2.step((above[0].1, above[1].1), DT).0;
    assert!(
        step > 0.0 && step < 2.0,
        "crossing radial deadzone starts with fine motion: {step}"
    );

    let diag = axis_events(&[HidAnalogStickState { x: 3400, y: 3400 }, HidAnalogStickState::default()]);
    let mut p3 = StickPointer::default();
    let (dx, dy) = p3.step((diag[0].1, diag[1].1), DT);
    assert!(
        dx > 0.0 && dy < 0.0,
        "libnx +y up maps to positive screen dx and negative screen dy"
    );
    assert!((dx.abs() - dy.abs()).abs() < 1e-4);
}

#[test]
fn frame_pacing_sleeps_idle_remainder_without_double_throttling_vsync() {
    assert_eq!(
        next_frame_delay(Duration::from_millis(17), FRAME_INTERVAL),
        Duration::ZERO
    );
    let idle_sleep = next_frame_delay(Duration::from_millis(2), FRAME_INTERVAL);
    assert!(idle_sleep > Duration::from_millis(13) && idle_sleep <= FRAME_INTERVAL);
}
