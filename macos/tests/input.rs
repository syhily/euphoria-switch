#![allow(clippy::unwrap_used)]

use euphoria_macos::input::button_name_for_keycode;
use euphoria_macos::input::game_point_to_window;
use euphoria_macos::input::vk;
use euphoria_macos::input::window_point_to_game;

#[test]
fn keycodes_match_original_windows_vk_names() {
    assert_eq!(button_name_for_keycode(vk::ANSI_A).as_deref(), Some("KEY_A"));
    assert_eq!(button_name_for_keycode(vk::ANSI_S).as_deref(), Some("KEY_S"));
    assert_eq!(button_name_for_keycode(vk::ANSI_L).as_deref(), Some("KEY_L"));
    assert_eq!(button_name_for_keycode(vk::ANSI_H).as_deref(), Some("KEY_H"));
    assert_eq!(button_name_for_keycode(vk::RETURN).as_deref(), Some("KEY_ENTER"));
    assert_eq!(button_name_for_keycode(vk::SPACE).as_deref(), Some("KEY_SPACE"));
    assert_eq!(button_name_for_keycode(vk::DELETE).as_deref(), Some("KEY_BS"));
    assert_eq!(
        button_name_for_keycode(vk::FORWARD_DELETE).as_deref(),
        Some("KEY_DELETE")
    );
    assert_eq!(button_name_for_keycode(vk::ESCAPE).as_deref(), Some("KEY_ESC"));
    assert_eq!(button_name_for_keycode(vk::CONTROL).as_deref(), Some("KEY_CTRL"));
    assert_eq!(button_name_for_keycode(vk::SHIFT).as_deref(), Some("KEY_SHIFT"));
    assert_eq!(button_name_for_keycode(vk::OPTION).as_deref(), Some("KEY_ALT"));
    assert_eq!(button_name_for_keycode(vk::HOME).as_deref(), Some("KEY_HOME"));
    assert_eq!(button_name_for_keycode(vk::F12).as_deref(), Some("KEY_F12"));
    assert_eq!(button_name_for_keycode(vk::F11).as_deref(), Some("KEY_F11"));
    assert_eq!(button_name_for_keycode(vk::UP_ARROW).as_deref(), Some("KEY_UP"));
    assert_eq!(button_name_for_keycode(vk::DOWN_ARROW).as_deref(), Some("KEY_DOWN"));
    assert_eq!(button_name_for_keycode(vk::KEYPAD_9).as_deref(), Some("KEY_NUM9"));
    assert_eq!(button_name_for_keycode(vk::KEYPAD_6).as_deref(), Some("KEY_NUM6"));

    for key in [
        "ENTER", "SPACE", "BS", "DELETE", "ESC", "CTRL", "SHIFT", "ALT", "HOME", "F12", "F11", "UP", "DOWN", "NUM9",
        "NUM6", "A", "S", "L", "H", "N", "M", "P", "C", "V", "W", "T", "Q", "E",
    ] {
        assert!(yu_model::input::button_code(key).is_some(), "missing VK code for {key}");
    }
    assert_eq!(
        button_name_for_keycode(vk::KEYPAD_CLEAR).as_deref(),
        Some("KEY_NUMLOCK")
    );
    assert_eq!(
        button_name_for_keycode(vk::ANSI_GRAVE).as_deref(),
        Some("KEY_CIRCUMFLEX")
    );
    assert_eq!(button_name_for_keycode(0xffff), None);
    for keycode in [
        vk::ANSI_A,
        vk::ANSI_SEMICOLON,
        vk::ANSI_MINUS,
        vk::ANSI_COMMA,
        vk::ANSI_PERIOD,
        vk::ANSI_SLASH,
        vk::ANSI_BACKSLASH,
        vk::ANSI_LEFT_BRACKET,
        vk::ANSI_RIGHT_BRACKET,
        vk::ANSI_GRAVE,
        vk::KEYPAD_CLEAR,
        vk::HELP,
    ] {
        let name = button_name_for_keycode(keycode).unwrap();
        assert!(
            yu_model::input::button_code(name.trim_start_matches("KEY_")).is_some(),
            "keycode {keycode:#x} mapped to {name} missing from engine button ABI"
        );
    }
}

#[test]
fn window_point_maps_into_aspect_fitted_game_viewport() {
    let view_w = 1280.0;
    let view_h = 720.0;
    let (cx, cy) = window_point_to_game(640.0, 360.0, view_w, view_h, 1024, 768).unwrap();
    assert!((cx - 511).abs() <= 1);
    assert!((cy - 383).abs() <= 1);
    assert!(window_point_to_game(-10.0, 10.0, view_w, view_h, 1024, 768).is_none());
    for gx in (0..1024).step_by(17) {
        for gy in (0..768).step_by(19) {
            let (wx, wy) = game_point_to_window(gx, gy, view_w, view_h, 1024, 768);
            assert_eq!(window_point_to_game(wx, wy, view_w, view_h, 1024, 768), Some((gx, gy)));
        }
    }
}
