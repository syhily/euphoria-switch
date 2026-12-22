#![allow(clippy::unwrap_used)]

use yu_host::emergency::emergency_escape_mode;

#[test]
fn tray_minimize_esc_mode_becomes_the_emergency_screen() {
    assert_eq!(emergency_escape_mode(Some(0)), Some(1));
    assert_eq!(emergency_escape_mode(Some(1)), None);
    assert_eq!(emergency_escape_mode(Some(2)), None);
    assert_eq!(emergency_escape_mode(Some(3)), None);
    assert_eq!(emergency_escape_mode(Some(4)), None);
    assert_eq!(emergency_escape_mode(None), None);
}
