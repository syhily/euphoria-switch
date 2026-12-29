#![allow(clippy::unwrap_used)]

use euphoria_linux::input;
use euphoria_linux::locale::UiLanguage;
use euphoria_linux::locale::language_from_tags;
use euphoria_linux::locale::locale_tags;
use winit::event::MouseButton;
use winit::event::MouseScrollDelta;
use winit::keyboard::KeyCode;

#[test]
fn keycode_mapping_matches_engine_key_names() {
    assert_eq!(input::button_name_for_keycode(KeyCode::KeyA).as_deref(), Some("KEY_A"));
    assert_eq!(
        input::button_name_for_keycode(KeyCode::Digit7).as_deref(),
        Some("KEY_7")
    );
    assert_eq!(
        input::button_name_for_keycode(KeyCode::Numpad0).as_deref(),
        Some("KEY_NUM0")
    );
    assert_eq!(
        input::button_name_for_keycode(KeyCode::Enter).as_deref(),
        Some("KEY_ENTER")
    );
    assert_eq!(
        input::button_name_for_keycode(KeyCode::NumpadEnter).as_deref(),
        Some("KEY_ENTER")
    );
    assert_eq!(
        input::button_name_for_keycode(KeyCode::Backspace).as_deref(),
        Some("KEY_BS")
    );
    assert_eq!(
        input::button_name_for_keycode(KeyCode::Delete).as_deref(),
        Some("KEY_DELETE")
    );
    assert_eq!(
        input::button_name_for_keycode(KeyCode::ControlLeft).as_deref(),
        Some("KEY_CTRL")
    );
    assert_eq!(
        input::button_name_for_keycode(KeyCode::AltRight).as_deref(),
        Some("KEY_ALT")
    );
    assert_eq!(
        input::button_name_for_keycode(KeyCode::Minus).as_deref(),
        Some("KEY_HYPHEN")
    );
    assert_eq!(
        input::button_name_for_keycode(KeyCode::Equal).as_deref(),
        Some("KEY_COLON")
    );
    assert_eq!(input::button_name_for_keycode(KeyCode::F24).as_deref(), Some("KEY_F24"));
    assert_eq!(input::button_name_for_keycode(KeyCode::SuperLeft), None);
}

#[test]
fn mouse_and_wheel_mapping() {
    assert_eq!(input::mouse_button_name(MouseButton::Left), Some("MOUSE_L"));
    assert_eq!(input::mouse_button_name(MouseButton::Right), Some("MOUSE_R"));
    assert_eq!(input::mouse_button_name(MouseButton::Middle), Some("MOUSE_M"));
    assert_eq!(input::mouse_button_name(MouseButton::Other(3)), None);
    assert_eq!(input::wheel_lines(&MouseScrollDelta::LineDelta(0.0, -1.5)), -1.5);
    assert!(
        (input::wheel_lines(&MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(
            0.0, 80.0
        ))) - 2.0)
            .abs()
            < 0.001
    );
}

#[test]
fn viewport_coordinate_mapping_and_letterbox_clipping() {
    assert_eq!(
        input::window_point_to_game(0.0, 0.0, 1024.0, 768.0, 512, 384),
        Some((0, 0))
    );
    assert_eq!(
        input::window_point_to_game(1024.0, 768.0, 1024.0, 768.0, 512, 384),
        Some((511, 383))
    );
    let (cx, cy) = input::game_point_to_window(256, 192, 1024.0, 768.0, 512, 384);
    let roundtrip = input::window_point_to_game(cx, cy, 1024.0, 768.0, 512, 384).unwrap();
    assert!((roundtrip.0 - 256).abs() <= 1);
    assert!((roundtrip.1 - 192).abs() <= 1);

    assert_eq!(input::window_point_to_game(-1.0, 100.0, 1024.0, 768.0, 512, 384), None);
    assert_eq!(input::window_point_to_game(10.0, 10.0, 0.0, 0.0, 512, 384), None);
}

#[test]
fn locale_tags_filter_c_and_empty_values() {
    let tags = locale_tags(
        Some("C".to_string()),
        Some("zh_TW.UTF-8".to_string()),
        Some("ja_JP.UTF-8".to_string()),
    );
    assert_eq!(tags, vec!["zh_TW.UTF-8".to_string(), "ja_JP.UTF-8".to_string()]);
    assert_eq!(
        locale_tags(None, Some("C.UTF-8".to_string()), Some("POSIX".to_string())),
        Vec::<String>::new()
    );
    assert_eq!(
        locale_tags(Some("  ".to_string()), Some("fr_FR".to_string()), None),
        vec!["fr_FR".to_string()]
    );
}

#[test]
fn language_detection_handles_chinese_variants_and_fallback() {
    assert_eq!(
        language_from_tags(&["zh-CN".to_string()]),
        UiLanguage::SimplifiedChinese
    );
    assert_eq!(
        language_from_tags(&["zh-Hant".to_string()]),
        UiLanguage::TraditionalChinese
    );
    assert_eq!(
        language_from_tags(&["zh_TW".to_string()]),
        UiLanguage::TraditionalChinese
    );
    assert_eq!(
        language_from_tags(&["zh_HK".to_string()]),
        UiLanguage::TraditionalChinese
    );
    assert_eq!(language_from_tags(&["ja_JP.UTF-8".to_string()]), UiLanguage::Japanese);
    assert_eq!(language_from_tags(&["en_US".to_string()]), UiLanguage::English);
    assert_eq!(language_from_tags(&["fr_FR".to_string()]), UiLanguage::English);
    assert_eq!(language_from_tags(&[]), UiLanguage::English);
}
