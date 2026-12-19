use yu_host::input::HostAction;
use yu_host::input::PointerMotion;
use yu_host::input::YuEvent;
use yu_host::input::adopt_engine_cursor;
use yu_host::input::advance_pointer_axis;
use yu_host::input::apply_axis_event;
use yu_host::input::axis_value;
use yu_host::input::button_names;
use yu_host::input::host_action;
use yu_host::input::map_coordinate;
use yu_host::input::pad_button_code;
use yu_host::input::pointer_velocity;
use yu_host::input::wheel_button;
use yu_host::input::wheel_direction;

#[test]
fn stick_axis_values_are_deadzoned_and_normalized() {
    assert_eq!(axis_value(0), 0.0);
    assert_eq!(axis_value(7999), 0.0);
    assert_eq!(axis_value(-8000), -8000.0 / 32768.0);
    assert_eq!(axis_value(8000), 8000.0 / 32767.0);
    assert_eq!(axis_value(i16::MIN), -1.0);
    assert_eq!(axis_value(i16::MAX), 1.0);
}

#[test]
fn coordinates_are_normalized_into_the_viewport() {
    assert_eq!(map_coordinate(160.0, 160, 960), 0.0);
    assert_eq!(map_coordinate(1120.0, 160, 960), 1.0);
    assert!((map_coordinate(640.0, 160, 960) - 0.5).abs() < 0.001);
    assert_eq!(map_coordinate(10.0, 160, 960), 0.0);
    assert_eq!(map_coordinate(5000.0, 160, 960), 1.0);
    assert_eq!(map_coordinate(50.0, 0, 0), 0.0);
}

#[test]
fn events_carry_their_kind_codes() {
    assert_eq!(YuEvent::quit().kind, 0);
    let pressed = YuEvent::button(13, true);
    assert_eq!((pressed.kind, pressed.code, pressed.value), (1, 13, 1));
    assert_eq!(YuEvent::button(2, false).value, 0);
    let cursor = YuEvent::cursor(0.25, 0.75);
    assert_eq!((cursor.kind, cursor.x, cursor.y), (2, 0.25, 0.75));
    let axis = YuEvent::axis(6, -0.5);
    assert_eq!((axis.kind, axis.x, axis.y), (6, -0.5, 0.0));
    let pad = YuEvent::pad_button(11, true);
    assert_eq!((pad.kind, pad.code, pad.value), (3, 11, 1));
}

#[test]
fn left_stick_y_reads_transmitted_axis_value() {
    let event = YuEvent::axis(6, -0.75);
    let mut pointer_stick = (0.0, 0.0);
    let mut scroll_y = 0.0;

    apply_axis_event(&mut pointer_stick, &mut scroll_y, &event);

    assert_eq!(pointer_stick, (0.0, -0.75));
    assert_eq!(scroll_y, 0.0);
}

#[test]
fn full_deflection_starts_precise_then_reaches_cruise_speed() {
    let mut motion = PointerMotion::default();
    let mut step = || motion.step((1.0, 0.0), 1.0 / 60.0).0;
    let first = step();
    let last = (0..30).map(|_| step()).last().unwrap();
    assert!(first <= 2.0 && last >= 15.0, "first={first}, last={last}");
}

#[test]
fn release_or_reversal_resets_motion_and_stalls_are_bounded() {
    let mut motion = PointerMotion::default();
    let dt = 1.0 / 60.0;
    for _ in 0..30 {
        motion.step((1.0, 0.0), dt);
    }
    assert!(motion.step((1.0, 0.0), 1.0).0 <= 60.0);
    assert!(motion.step((-1.0, 0.0), dt).0.abs() < 2.0);
    for _ in 0..30 {
        motion.step((-1.0, 0.0), dt);
    }
    assert_eq!(motion.step((0.0, 0.0), dt), (0.0, 0.0));
    assert!(motion.step((-1.0, 0.0), dt).0.abs() < 2.0);
}

#[test]
fn pointer_speed_scales_with_deflection() {
    let (slow, _) = pointer_velocity((0.25, 0.0), 1.0, 1.0);
    let (mid, _) = pointer_velocity((0.5, 0.0), 1.0, 1.0);
    let (fast, _) = pointer_velocity((1.0, 0.0), 1.0, 1.0);

    assert!((slow - 18.75).abs() < 0.001);
    assert!((mid - 150.0).abs() < 0.001);
    assert!((fast - 1200.0).abs() < 0.001);
    assert!(slow < mid / 4.0);
    assert!(mid < fast / 4.0);
}

#[test]
fn pointer_diagonal_stays_within_max_speed() {
    let (dx, dy) = pointer_velocity((1.0, 1.0), 1.0, 1.0);
    assert!((dx.hypot(dy) - 1200.0).abs() < 0.001);
}

#[test]
fn subpixel_pointer_movement_is_accumulated() {
    let (x, carry) = advance_pointer_axis(10, 0.0, 0.4, 100);
    assert_eq!(x, 10);
    assert!((carry - 0.4).abs() < 0.001);

    let (x, carry) = advance_pointer_axis(x, carry, 0.4, 100);
    assert_eq!(x, 10);
    assert!((carry - 0.8).abs() < 0.001);

    let (x, carry) = advance_pointer_axis(x, carry, 0.4, 100);
    assert_eq!(x, 11);
    assert!((carry - 0.2).abs() < 0.001);
}

#[test]
fn pointer_axis_clamps_without_keeping_fraction() {
    assert_eq!(advance_pointer_axis(100, 0.5, 10.0, 100), (100, 0.0));
    assert_eq!(advance_pointer_axis(0, 0.5, -10.0, 100), (0, 0.0));
}

#[test]
fn engine_cursor_warp_moves_the_pointer() {
    let mut cursor = (512, 384);
    let mut sent = Some((512, 384));
    let mut subpixel = (0.4, 0.25);
    adopt_engine_cursor(&mut cursor, &mut sent, &mut subpixel, (512, 384));
    assert_eq!(cursor, (512, 384));
    assert_eq!(subpixel, (0.4, 0.25), "unchanged without a warp");
    adopt_engine_cursor(&mut cursor, &mut sent, &mut subpixel, (100, 200));
    assert_eq!(cursor, (100, 200));
    assert_eq!(sent, Some((100, 200)));
    assert_eq!(subpixel, (0.0, 0.0));
    let (x, carry) = advance_pointer_axis(cursor.0, subpixel.0, 1.6, 1023);
    assert_eq!(x, 101, "motion continues from the warped point");
    assert!((carry - 0.6).abs() < 0.001);
}

#[test]
fn wheel_axis_drives_the_engine_wheel_counters() {
    let mut pointer_stick = (0.0, 0.0);
    let mut scroll_y = 0.0;
    apply_axis_event(&mut pointer_stick, &mut scroll_y, &YuEvent::axis(7, -1.0));
    assert_eq!(pointer_stick, (0.0, 0.0));
    let direction = wheel_direction(scroll_y);
    assert_eq!(direction, -1, "negative scroll is wheel up");
    let up = wheel_button(direction).expect("wheel up button");
    assert_eq!(up, "MOUSE_U");
    let code = yu_model::input::button_code(up).expect("engine button code");
    assert_eq!(code, 5, "MOUSE_U is engine counter 5, the WHEEL-flag wheel counter");
    let mut timeline = yu_model::input::InputTimeline::new();
    timeline.set(
        0,
        yu_model::input::InputFrame::new(std::iter::empty::<&str>()).with_pulse(up),
    );
    timeline.set(1, yu_model::input::InputFrame::new(std::iter::empty::<&str>()));
    let mut state = yu_model::input::InputState::new();
    state.advance(0, &timeline);
    assert_eq!(state.counter_code(5), 1);
    state.advance(1, &timeline);
    assert_eq!(state.counter_code(5), -1, "a pulse releases the next frame");

    apply_axis_event(&mut pointer_stick, &mut scroll_y, &YuEvent::axis(7, 1.0));
    let direction = wheel_direction(scroll_y);
    let down = wheel_button(direction).expect("positive scroll is wheel down");
    assert_eq!(down, "MOUSE_D");
    assert_eq!(yu_model::input::button_code(down), Some(6));
    assert_eq!(wheel_direction(0.2), 0);
    assert_eq!(wheel_button(0), None);
}

#[test]
fn a_and_touch_map_to_left_click() {
    assert_eq!(button_names(1), &["MOUSE_L"]);
    assert_eq!(button_names(13), &["MOUSE_L"]);
}

#[test]
fn b_cancels_once_without_also_sending_escape() {
    assert_eq!(button_names(2), &["MOUSE_R"]);
    assert_eq!(button_names(1), &["MOUSE_L"]);
}

#[test]
fn special_buttons_have_distinct_game_actions() {
    assert_eq!(host_action(16), Some(HostAction::SaveMenu));
    assert_eq!(host_action(17), Some(HostAction::LoadMenu));
    assert_eq!(host_action(18), Some(HostAction::Config));
    assert_eq!(host_action(19), Some(HostAction::QuickSave));
    assert_eq!(HostAction::SaveMenu.label(), b"ES.GAMEMAIN.BTN.SAVE.ON");
    assert_eq!(HostAction::LoadMenu.label(), b"ES.GAMEMAIN.BTN.LOAD.ON");
    assert_eq!(HostAction::Config.label(), b"ES.GAMEMAIN.BTN.MENU.ON");
    assert_eq!(HostAction::QuickSave.label(), b"ES.GAMEMAIN.BTN.QSAVE.ON.LEnd");
}

#[test]
fn config_entry_and_cancel_use_page_specific_scripts() {
    assert_eq!(HostAction::Config.title_label(), b"ES.TITLE.BTN.CONFIG.ON");
    assert_eq!(HostAction::CloseConfig.label(), b"ES.CONFIG.BTN.BACK.ON");
}

#[test]
fn joydual_right_face_buttons_keep_their_game_actions() {
    assert_eq!(pad_button_code(0), 1);
    assert_eq!(pad_button_code(1), 2);
    assert_eq!(pad_button_code(2), 16);
    assert_eq!(pad_button_code(3), 17);
    assert_eq!(pad_button_code(6), 18);
    assert_eq!(pad_button_code(10), 19);
}

#[test]
fn joydual_left_direction_buttons_map_to_engine_direction_keys() {
    assert_eq!(pad_button_code(11), 7);
    assert_eq!(pad_button_code(12), 8);
    assert_eq!(pad_button_code(13), 9);
    assert_eq!(pad_button_code(14), 10);
    assert_eq!(button_names(pad_button_code(11)), &["KEY_UP"]);
    assert_eq!(button_names(pad_button_code(12)), &["KEY_DOWN"]);
    assert_eq!(button_names(pad_button_code(13)), &["KEY_LEFT"]);
    assert_eq!(button_names(pad_button_code(14)), &["KEY_RIGHT"]);
}
mod pointer;
