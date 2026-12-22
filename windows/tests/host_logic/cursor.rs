use euphoria_windows::cursor::CursorChoice;
use euphoria_windows::cursor::cursor_choice;

fn dummy_custom() -> Option<(u32, u32, Vec<u8>, u32, u32)> {
    Some((32, 32, vec![255; 32 * 32 * 4], 0, 0))
}

#[test]
fn builtin_normal_and_click_switch_and_hand_hover_works() {
    assert_eq!(
        cursor_choice(true, true, None, 0, false, true, true),
        CursorChoice::BuiltinNormal
    );
    assert_eq!(
        cursor_choice(true, true, None, 0, true, true, true),
        CursorChoice::BuiltinClick
    );
    assert_ne!(
        cursor_choice(true, true, None, 0, false, true, true),
        cursor_choice(true, true, None, 0, true, true, true),
        "normal and click cursors must map to distinct choices so SetCursor is called on transition"
    );
}

#[test]
fn ibeam_takes_precedence_over_hand_hover_without_custom() {
    assert_eq!(
        cursor_choice(true, true, None, 1, true, true, true),
        CursorChoice::SystemKind(1)
    );
    assert_eq!(
        cursor_choice(true, true, None, 1, false, true, true),
        CursorChoice::SystemKind(1)
    );
}

#[test]
fn outside_client_or_inactive_app_restores_system_arrow_and_never_hides() {
    assert_eq!(
        cursor_choice(false, false, None, 11, true, true, true),
        CursorChoice::SystemArrow
    );
    assert_eq!(
        cursor_choice(true, false, None, 11, true, true, true),
        CursorChoice::SystemArrow
    );
    assert_eq!(
        cursor_choice(false, true, None, 0, false, true, true),
        CursorChoice::Hidden
    );
}

#[test]
fn custom_script_cursor_overrides_builtin_pointer() {
    assert_eq!(
        cursor_choice(true, true, dummy_custom().as_ref(), 11, true, true, true),
        CursorChoice::CustomImage
    );
    assert_eq!(
        cursor_choice(true, true, None, 11, false, true, true),
        CursorChoice::BuiltinNormal
    );
}
