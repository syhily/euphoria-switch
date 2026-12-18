use yu_rt::sysvar::*;
use yu_rt::value::Value;
use yu_rt::vm::HostLocalTime;

#[test]
fn gamepad_names_and_legacy_button_numbers_resolve_to_expected_codes() {
    assert_eq!(parse_pad_name("_PAD_UP"), Some(("UP", false)));
    assert_eq!(parse_pad_name("_PADNUM_BUTTON12"), Some(("BUTTON12", true)));
    assert_eq!(parse_pad_name("_KEY_A"), None);
    assert_eq!(pad_code("UP", &[2]), Some(yu_rt::input::pad_dir_code(0, 2)));
    assert_eq!(
        pad_code("LEFT", &[1]),
        Some(yu_rt::input::pad_dir_code(2, 1))
    );
    assert_eq!(
        pad_code("BUTTON", &[1, 3]),
        Some(yu_rt::input::pad_button_code(1, 3))
    );
    assert_eq!(
        pad_code("BUTTON1", &[2]),
        Some(yu_rt::input::pad_button_code(2, 0))
    );
    assert_eq!(
        pad_code("BUTTON32", &[2]),
        Some(yu_rt::input::pad_button_code(2, 31))
    );
    assert_eq!(pad_code("BUTTON0", &[2]), None);
    assert_eq!(pad_code("BUTTON33", &[2]), None);
    assert_eq!(pad_code("BUTTON1", &[]), None);
}

#[test]
fn civil_date_epoch() {
    assert_eq!(civil_from_days(0), (1970, 1, 1, 4));
    assert_eq!(civil_from_days(1), (1970, 1, 2, 5));
}

#[test]
fn time_field_columns_are_bounded() {
    assert!(time_field(0, 0).is_ok());
    assert!(time_field(0, 8).is_err());
}

#[test]
fn civil_days_round_trip() {
    for (y, m, d) in [(1970, 1, 1), (2000, 2, 29), (2026, 10, 26), (2026, 12, 31)] {
        let days = days_from_civil(y, m, d);
        let (cy, cm, cd, _) = civil_from_days(days);
        assert_eq!((cy, cm, cd), (y, m, d));
    }
}

#[test]
fn local_time_fields_and_midnight_carry() {
    let base = HostLocalTime::new(2026, 10, 26, 23, 59, 59, 900).expect("valid local time");
    let field = |elapsed, col| time_field_local(base, elapsed, col).expect("field");
    assert_eq!(field(0, 0), Value::Int(2026));
    assert_eq!(field(0, 1), Value::Int(10));
    assert_eq!(field(0, 2), Value::Int(26));
    assert_eq!(
        field(0, 3),
        Value::Int(1),
        "2026-10-26 = Monday with 0=Sunday"
    );
    assert_eq!(field(0, 4), Value::Int(23));
    assert_eq!(field(0, 5), Value::Int(59));
    assert_eq!(field(0, 6), Value::Int(59));
    assert_eq!(field(0, 7), Value::Int(900));

    assert_eq!(field(200, 2), Value::Int(27));
    assert_eq!(field(200, 3), Value::Int(2), "2026-10-27 = Tuesday");
    assert_eq!(field(200, 4), Value::Int(0));
    assert_eq!(field(200, 5), Value::Int(0));
    assert_eq!(field(200, 6), Value::Int(0));
    assert_eq!(field(200, 7), Value::Int(100));
}

#[test]
fn host_local_time_rejects_out_of_range() {
    assert!(HostLocalTime::new(2026, 13, 1, 0, 0, 0, 0).is_none());
    assert!(HostLocalTime::new(2026, 1, 32, 0, 0, 0, 0).is_none());
    assert!(HostLocalTime::new(2026, 1, 1, 24, 0, 0, 0).is_none());
    assert!(HostLocalTime::new(2026, 1, 1, 0, 60, 0, 0).is_none());
    assert!(HostLocalTime::new(2026, 1, 1, 0, 0, 60, 0).is_none());
    assert!(HostLocalTime::new(2026, 1, 1, 0, 0, 0, 1000).is_none());
    assert!(HostLocalTime::new(2026, 1, 1, 0, 0, 0, 0).is_some());
}
