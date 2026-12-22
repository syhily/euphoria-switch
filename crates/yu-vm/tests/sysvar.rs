#![allow(clippy::unwrap_used)]

use yu_model::value::Value;
use yu_vm::sysvar::civil_from_days;
use yu_vm::sysvar::days_from_civil;
use yu_vm::sysvar::pad_code;
use yu_vm::sysvar::parse_pad_name;
use yu_vm::sysvar::time_field;
use yu_vm::sysvar::time_field_local;
use yu_vm::vm::HostLocalTime;

#[test]
fn gamepad_names_and_legacy_button_numbers_resolve_to_expected_codes() {
    assert_eq!(parse_pad_name("_PAD_UP"), Some(("UP", false)));
    assert_eq!(parse_pad_name("_PADNUM_BUTTON12"), Some(("BUTTON12", true)));
    assert_eq!(parse_pad_name("_KEY_A"), None);
    assert_eq!(pad_code("UP", &[2]), Some(yu_model::input::pad_dir_code(0, 2)));
    assert_eq!(pad_code("LEFT", &[1]), Some(yu_model::input::pad_dir_code(2, 1)));
    assert_eq!(
        pad_code("BUTTON", &[1, 3]),
        Some(yu_model::input::pad_button_code(1, 3))
    );
    assert_eq!(pad_code("BUTTON1", &[2]), Some(yu_model::input::pad_button_code(2, 0)));
    assert_eq!(
        pad_code("BUTTON32", &[2]),
        Some(yu_model::input::pad_button_code(2, 31))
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
    assert_eq!(field(0, 3), Value::Int(1), "2026-10-26 = Monday with 0=Sunday");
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

#[test]
fn scalar_and_text_sysvars_read_back_their_own_values_by_id() {
    use yu_format::Codec;
    use yu_model::value::VarRef;
    use yu_model::value::VarSpace;
    use yu_vfs::DirSource;
    use yu_vm::BootConfig;
    use yu_vm::Vm;
    use yu_vm::vm::ExecState;

    struct TempDir(std::path::PathBuf);
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = TempDir(std::env::temp_dir().join(format!("yu-sysvar-id-{}-{nanos}", std::process::id())));
    yu_test_support::synthetic::write_aot_fixture(&dir.0).expect("write fixture");
    let source = DirSource::open(&dir.0, Codec::Cp932).expect("open fixture dir");
    let cfg = BootConfig {
        script_key: yu_format::key::SCRIPT_KEY,
        record_events: false,
        ..BootConfig::default()
    };
    let mut vm = Vm::boot(Box::new(source), cfg).expect("boot vm");
    vm.set_screen(1280, 720);
    vm.set_menu_code(4242);

    let st = ExecState::new(0, 0);
    let read_named = |space: VarSpace, name: &str| {
        let id = vm.sysvars().id(name).unwrap_or_else(|| panic!("{name} in sysvar ABI"));
        yu_vm::sysvar::read(&vm, &st, VarRef::new(space, id), &[])
            .unwrap_or_else(|e| panic!("read {name} (id {id}): {e}"))
    };

    assert_eq!(read_named(VarSpace::Dollar, "_TEXT_FLAG"), Value::Str(vm.text_flags()));
    assert_eq!(read_named(VarSpace::Dollar, "_TEXT"), Value::Str(vm.current_text()));
    assert_eq!(read_named(VarSpace::At, "_TEXT_NUM"), Value::Int(vm.text_total()));
    assert_eq!(read_named(VarSpace::At, "_MENUCODE"), Value::Int(4242));
    assert_eq!(
        read_named(VarSpace::At, "_SYSTEM_VERSION"),
        Value::Int(i64::from(vm.engine_version()) * 1000)
    );
    assert_eq!(read_named(VarSpace::At, "_SCREEN_SIZE_X"), Value::Int(1280));
    assert_eq!(read_named(VarSpace::At, "_SCREEN_SIZE_Y"), Value::Int(720));
    assert_eq!(
        read_named(VarSpace::At, "_SCREEN_COLOR"),
        Value::Int(i64::from(vm.screen_color()))
    );
    assert_eq!(read_named(VarSpace::At, "_DXMODE"), Value::Int(i64::from(vm.dx_mode())));
    assert_eq!(
        read_named(VarSpace::At, "_SAVE_PATH_TYPE"),
        Value::Int(vm.save_path_type())
    );
    assert_eq!(
        read_named(VarSpace::At, "_DEBUGMODE"),
        Value::Int(i64::from(vm.debug_mode()))
    );
    assert_eq!(
        read_named(VarSpace::At, "_MEDIA_READONLY"),
        Value::Int(i64::from(vm.media_readonly()))
    );
    assert_eq!(
        read_named(VarSpace::At, "_OS_SOUND"),
        Value::Int(i64::from(vm.os_sound()))
    );
    assert_eq!(read_named(VarSpace::At, "_RET"), Value::Int(999));
    let project_id = vm.sysvars().id("_PROJECT_PATH").expect("_PROJECT_PATH");
    if let Ok(value) = yu_vm::sysvar::read(&vm, &st, VarRef::new(VarSpace::Dollar, project_id), &[]) {
        assert!(
            matches!(value, Value::Str(_)),
            "_PROJECT_PATH must read as a string, got {value:?}"
        );
    }
}
