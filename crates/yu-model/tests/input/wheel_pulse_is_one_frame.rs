use yu_model::input::InputFrame;
use yu_model::input::InputState;
use yu_model::input::InputTimeline;
use yu_model::input::MouseSettingsPatch;

#[test]
fn wheel_pulse_is_one_frame() {
    let mut tl = InputTimeline::new();
    tl.set(0, InputFrame::new(std::iter::empty::<&str>()).with_pulse("MOUSE_U"));
    tl.set(1, InputFrame::new(std::iter::empty::<&str>()));
    let mut st = InputState::new();
    st.advance(0, &tl);
    assert_eq!(st.counter("MOUSE_U"), 1, "pulse frame = 1");
    st.advance(1, &tl);
    assert_eq!(st.counter("MOUSE_U"), -1, "auto-release the next frame");
}

#[test]
fn last_key_and_mouse_codes_follow_engine() {
    let mut tl = InputTimeline::new();
    tl.set(0, InputFrame::new(std::iter::empty::<&str>()));
    tl.set(1, InputFrame::new(["KEY_A"]));
    tl.set(2, InputFrame::new(std::iter::empty::<&str>()));
    tl.set(3, InputFrame::new(["MOUSE_L"]));
    let mut st = InputState::new();
    for frame in 0..=3 {
        st.advance(frame, &tl);
    }
    assert_eq!(st.keylast(), 65, "_KEYLAST = VK_A");
    assert_eq!(st.mouselast(), 1, "_MOUSELAST = left button code 1");
}

#[test]
fn inp_write_uses_same_clamp_as_named_buttons() {
    let mut st = InputState::new();
    st.set_counter_code(0x5a, 7);
    assert_eq!(
        st.inp(0x5a).unwrap(),
        0,
        "positive write-backs clear to 0 when not held"
    );
    let mut tl = InputTimeline::new();
    tl.set(0, InputFrame::new(["KEY_Z"]));
    st.advance(0, &tl);
    st.set_counter_code(0x5a, 7);
    assert_eq!(st.inp(0x5a).unwrap(), 7, "positive values persist while held");
}

#[test]
fn mouse_settings_are_script_visible() {
    let mut st = InputState::new();
    st.apply_mouse(MouseSettingsPatch {
        mode: Some(1),
        time_ms: Some(1500),
        move_reactive: Some(1),
        click_reactive: Some(0),
        wheel_reactive: Some(0),
        cursor: Some(11),
        x: Some(50),
        y: Some(20),
        hx: Some(8),
        hy: Some(8),
        id: Some(b"ES.MCURSOR"),
    });
    let s = st.settings();
    assert_eq!(s.mouse_mode, 1);
    assert_eq!(s.mouse_time_ms, 1500);
    assert!(s.move_reactive && !s.click_reactive && !s.wheel_reactive);
    assert_eq!(s.cursor, 11);
    assert_eq!(s.cursor_hotspot, (8, 8));
    assert_eq!(st.cursor(), (50, 20));
    assert_eq!(s.cursor_id, b"ES.MCURSOR");
    assert_eq!(st.take_cursor_warp(), Some((Some(50), Some(20))));
}
