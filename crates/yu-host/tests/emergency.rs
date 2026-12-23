#![allow(clippy::unwrap_used)]

use yu_host::emergency::tray_mode_replacement;

#[test]
fn tray_minimize_esc_mode_becomes_the_emergency_screen() {
    assert_eq!(tray_mode_replacement(Some(0)), Some(1));
    assert_eq!(tray_mode_replacement(Some(1)), None);
    assert_eq!(tray_mode_replacement(Some(2)), None);
    assert_eq!(tray_mode_replacement(Some(3)), None);
    assert_eq!(tray_mode_replacement(Some(4)), None);
    assert_eq!(tray_mode_replacement(None), None);
}
