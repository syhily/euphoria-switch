use yu_log::Boundary;

use crate::value::{Value, VarRef};
use crate::vm::{ExecState, HostLocalTime, Vm};
use crate::{code, diag};

pub fn read(vm: &Vm, st: &ExecState, var: VarRef, indices: &[i64]) -> Result<Value, yu_log::Diag> {
    let Some(decl) = vm.sysvars().get(var.id) else {
        return Err(diag::fatal(
            code::rt::SYSVAR_UNIMPLEMENTED,
            Boundary::Script,
            format!(
                "system variable id {} exceeds the system-variable ABI table range",
                var.id
            ),
        ));
    };
    let name = decl.name.as_str();

    if let Some(result) = vm.other_sysvar_get(st, var, indices) {
        return result;
    }
    match name {
        "_LC" => Ok(Value::Int(st.loops.last().map(|l| l.counter).unwrap_or(0))),

        "_PINT" | "_PFLT" | "_PSTR" => {
            let n = param_index(indices)?;
            let frame = st.frames.last().ok_or_else(|| {
                diag::fatal(
                    code::rt::INTERNAL,
                    Boundary::Script,
                    "reading _PINT/_PFLT/_PSTR with no call frame",
                )
            })?;
            match name {
                "_PINT" => Ok(frame.args[n].clone().unwrap_or(Value::Int(0))),
                "_PFLT" => Ok(Value::Float(
                    frame.args[n]
                        .as_ref()
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0),
                )),
                _ => Ok(frame.args[n]
                    .clone()
                    .unwrap_or_else(|| Value::Str(Vec::new()))),
            }
        }
        "_PFLG" => {
            let n = param_index(indices)?;
            Ok(Value::Int(
                st.frames.last().map(|f| f.arg_flags[n] as i64).unwrap_or(0),
            ))
        }
        "_RINT" | "_RFLT" | "_RSTR" => {
            let n = param_index(indices)?;
            let frame = st.frames.last().ok_or_else(|| {
                diag::fatal(
                    code::rt::INTERNAL,
                    Boundary::Script,
                    "reading _RINT/_RFLT/_RSTR with no call frame",
                )
            })?;
            match name {
                "_RINT" => Ok(frame.ret[n].clone().unwrap_or(Value::Int(0))),
                "_RFLT" => Ok(Value::Float(
                    frame.ret[n]
                        .as_ref()
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0),
                )),
                _ => Ok(frame.ret[n]
                    .clone()
                    .unwrap_or_else(|| Value::Str(Vec::new()))),
            }
        }
        "_RFLG" => {
            let n = param_index(indices)?;
            Ok(Value::Int(
                st.frames.last().map(|f| f.ret_flags[n] as i64).unwrap_or(0),
            ))
        }

        "_TINT" | "_TFLT" | "_TSTR" => {
            let n = param_index(indices)?;
            match name {
                "_TINT" => Ok(Value::Int(st.task_ints[n])),
                "_TFLT" => Ok(Value::Float(st.task_floats[n])),
                _ => Ok(Value::Str(st.task_strs[n].clone())),
            }
        }

        "_CHR" => {
            let [v] = indices else {
                return Err(diag::unimplemented(
                    code::rt::SYSVAR_UNIMPLEMENTED,
                    Boundary::Script,
                    "_CHR needs 1 index (the byte value); no manual page (DIV-RT-007)".to_string(),
                ));
            };
            Ok(Value::Str(vec![(*v & 0xff) as u8]))
        }

        "_SYSTEM_FRAME" | "_SYSTEM_TASKFRAME" | "_SYSTEM_TIME" => Err(undoc(name)),

        "_TIME" => {
            let (row, col) = match indices {
                [r, c] => (*r, *c),
                _ => {
                    return Err(diag::fatal(
                        code::rt::SYSVAR_UNIMPLEMENTED,
                        Boundary::Script,
                        "_TIME needs two indices (row 0=current / 1=startup, column 0..7)",
                    ))
                }
            };
            match vm.local_time() {
                Some(base) => {
                    let elapsed = if row == 0 {
                        vm.now_ms().wrapping_sub(vm.start_ms()) as i64
                    } else {
                        0
                    };
                    time_field_local(base, elapsed, col)
                }
                None => {
                    let base = if row == 0 { vm.now_ms() } else { vm.start_ms() };
                    time_field(base, col)
                }
            }
        }

        "_OS_TIME" => {
            let idx = indices.first().copied().unwrap_or(0);
            match idx {
                1 => Ok(Value::Int(vm.now_ms().wrapping_sub(vm.start_ms()) as i64)),
                0 => Err(diag::unimplemented(
                    code::rt::SYSVAR_UNIMPLEMENTED,
                    Boundary::Script,
                    "_OS_TIME(0) needs the host-injected OS uptime; the kernel reads no wall clock (A3/DIV-RT-009)",
                )),
                other => Err(diag::fatal(
                    code::rt::SYSVAR_UNIMPLEMENTED,
                    Boundary::Script,
                    format!("_OS_TIME index {other} outside the manual's 0..1"),
                )),
            }
        }

        "_PAI" => Ok(Value::Float(std::f64::consts::PI)),

        "_DEBUGMODE" => Ok(Value::Int(vm.debug_mode() as i64)),

        "_SYSTEM_VERSION" => Ok(Value::Int(vm.engine_version() as i64 * 1000)),

        "_SCREEN_SIZE_X" => Ok(Value::Int(vm.screen().0 as i64)),
        "_SCREEN_SIZE_Y" => Ok(Value::Int(vm.screen().1 as i64)),

        "_MEDIA_READONLY" => Ok(Value::Int(vm.media_readonly() as i64)),
        "_OS_SOUND" => Ok(Value::Int(vm.os_sound() as i64)),

        "_SCREEN_COLOR" => Ok(Value::Int(vm.screen_color() as i64)),

        "_DXMODE" => Ok(Value::Int(vm.dx_mode() as i64)),

        "_ARGC" => Ok(Value::Int(vm.argv().len() as i64)),
        "_ARGV" => {
            let n = indices.first().copied().unwrap_or(0);
            if n < 0 {
                return Ok(Value::Str(Vec::new()));
            }
            Ok(Value::Str(
                vm.argv().get(n as usize).cloned().unwrap_or_default(),
            ))
        }

        "_SYSTEM_PATH" | "_SAVE_PATH" | "_APPDATA_PATH" | "_PERSONAL_PATH" | "_PROJECT_PATH" => {
            let p = vm.host_paths();
            let v = match name {
                "_SYSTEM_PATH" => &p.system_path,
                "_SAVE_PATH" => &p.save_path,
                "_APPDATA_PATH" => &p.appdata_path,
                "_PERSONAL_PATH" => &p.personal_path,
                _ => &p.project_path,
            };
            match v {
                Some(bytes) => Ok(Value::Str(bytes.clone())),
                None => Err(diag::unimplemented(
                    code::rt::SYSVAR_UNIMPLEMENTED,
                    Boundary::Script,
                    format!("{name}: the host did not inject a path (A2: the kernel does not guess filesystem layouts; DIV-RT-010)"),
                )),
            }
        }

        "_PAD_NUMBER" => Ok(Value::Int(0)),

        _ if name.starts_with("_KEY_")
            || name.starts_with("_MOUSE_")
            || name.starts_with("_PAD_")
            || name.starts_with("_PADNUM_") =>
        {
            read_button(vm, name, indices, var.id)
        }

        _ if name.starts_with("_KEYNUM_") || name.starts_with("_MOUSENUM_") => {
            let count = vm
                .binding()
                .count_code_of_id(var.id)
                .map(|code| vm.input().count_code(code))
                .unwrap_or(0);
            Ok(Value::Int(count))
        }

        "_INP" => {
            let idx = indices.first().copied().unwrap_or(0);
            vm.input().inp(idx).map(Value::Int)
        }

        "_KEYLAST" => Ok(Value::Int(vm.input().keylast())),
        "_MOUSELAST" => Ok(Value::Int(vm.input().mouselast())),

        _ if name.starts_with("_CODE_") => {
            let base = name.strip_prefix("_CODE_").unwrap_or("");
            match (base, indices) {
                ("PAD_UP", [n]) | ("PAD_DOWN", [n]) | ("PAD_LEFT", [n]) | ("PAD_RIGHT", [n]) => {
                    let dir = match base {
                        "PAD_UP" => 0,
                        "PAD_DOWN" => 1,
                        "PAD_LEFT" => 2,
                        _ => 3,
                    };
                    Ok(Value::Int(crate::input::pad_dir_code(dir, *n)))
                }
                ("PAD_BUTTON", [n, m]) => Ok(Value::Int(crate::input::pad_button_code(*n, *m))),
                (_, []) => {
                    let default = vm.binding().code_of_id(var.id).ok_or_else(|| {
                        diag::fatal(
                            code::rt::SYSVAR_UNIMPLEMENTED,
                            Boundary::Script,
                            format!("{name}: the project's ycd declares this code variable, but the engine button-code table has no such name"),
                        )
                    })?;
                    Ok(Value::Int(vm.input().code_value(var.id, default)))
                }
                _ => Err(diag::fatal(
                    code::rt::SYSVAR_UNIMPLEMENTED,
                    Boundary::Script,
                    format!("{name}: index shape mismatch (scalar or [n]/[n,m])"),
                )),
            }
        }

        "_TEXT" => Ok(Value::Str(vm.current_text())),

        "_TEXT_FLAG" => Ok(Value::Str(vm.text_flags())),

        "_TEXT_NUM" => Ok(Value::Int(vm.text_total())),

        "_MENUCODE" => Ok(Value::Int(vm.menu_code())),

        "_WINDOW_EXEC_MAX" | "_WINDOW_EXEC_MIN" | "_WINDOW_EXEC_CLOSE" | "_WINDOW_EXEC_CAPTION" => {
            Ok(Value::Int(
                vm.window_exec(name.rsplit('_').next().unwrap_or("")),
            ))
        }

        "_WINDOW_INIT_POS" => Ok(Value::Int(vm.window_init_pos())),

        "_SAVE_PATH_TYPE" => Ok(Value::Int(vm.save_path_type())),

        "_RET" => Ok(Value::Int(999)),

        _ => Err(undoc(name)),
    }
}

fn parse_pad_name(name: &str) -> Option<(&str, bool)> {
    let button = name.trim_start_matches('_');
    let is_num = name.starts_with("_PADNUM_");
    button
        .strip_prefix("PADNUM_")
        .or_else(|| button.strip_prefix("PAD_"))
        .map(|rest| (rest, is_num))
}

fn pad_code(rest: &str, indices: &[i64]) -> Option<i64> {
    match (rest, indices) {
        ("UP" | "DOWN" | "LEFT" | "RIGHT", [n]) => {
            let dir = match rest {
                "UP" => 0,
                "DOWN" => 1,
                "LEFT" => 2,
                _ => 3,
            };
            Some(crate::input::pad_dir_code(dir, *n))
        }
        ("BUTTON", [n, m]) => Some(crate::input::pad_button_code(*n, *m)),
        (button, [n]) if button.starts_with("BUTTON") => {
            let number = button["BUTTON".len()..].parse::<i64>().ok()?;
            (1..=32)
                .contains(&number)
                .then(|| crate::input::pad_button_code(*n, number - 1))
        }
        _ => None,
    }
}

fn read_button(vm: &Vm, name: &str, indices: &[i64], id: u16) -> Result<Value, yu_log::Diag> {
    if indices.is_empty() {
        if let Some(code) = vm.binding().key_code_of_id(id) {
            return Ok(Value::Int(vm.input().counter_code(i64::from(code))));
        }
    }

    match name {
        "_MOUSE_X" => return Ok(Value::Int(vm.input().cursor().0)),
        "_MOUSE_Y" => return Ok(Value::Int(vm.input().cursor().1)),

        "_MOUSE_X0" => return Ok(Value::Int(vm.input().cursor().0)),
        "_MOUSE_Y0" => return Ok(Value::Int(vm.input().cursor().1)),
        "_MOUSE_X1" | "_MOUSE_X2" | "_MOUSE_X3" | "_MOUSE_Y1" | "_MOUSE_Y2" | "_MOUSE_Y3" => {
            return Ok(Value::Int(0))
        }
        "_KEY_ANY" => return Ok(Value::Int(vm.input().any_counter())),
        _ => {}
    }
    let button = name.trim_start_matches('_');

    if let Some((rest, is_num)) = parse_pad_name(name) {
        let code = pad_code(rest, indices).ok_or_else(|| {
            diag::fatal(
                code::rt::SYSVAR_UNIMPLEMENTED,
                Boundary::Script,
                format!("{name}: index shape mismatch (gamepad needs [n] or [n,m])"),
            )
        })?;
        return Ok(Value::Int(vm.input().pad_counter(code, is_num)));
    }
    if !indices.is_empty() {
        return Err(diag::fatal(
            code::rt::SYSVAR_UNIMPLEMENTED,
            Boundary::Script,
            format!("{name} is a scalar but got {} indices", indices.len()),
        ));
    }
    let id = vm.binding().key_id(button).ok_or_else(|| {
        diag::fatal(
            code::rt::SYSVAR_UNIMPLEMENTED,
            Boundary::Script,
            format!(
                "{name}: the project's ycd does not declare this button (input binding missing)"
            ),
        )
    })?;
    let _ = id;
    Ok(Value::Int(vm.input().counter(button)))
}

fn param_index(indices: &[i64]) -> Result<usize, yu_log::Diag> {
    let n = indices.first().copied().unwrap_or(1);
    if !(1..=16).contains(&n) {
        return Err(diag::fatal(
            code::rt::SYSVAR_UNIMPLEMENTED,
            Boundary::Script,
            format!("parameter number {n} outside 1..16 (manual wording)"),
        ));
    }
    Ok((n - 1) as usize)
}

fn time_field(ms: u32, col: i64) -> Result<Value, yu_log::Diag> {
    time_field_ms(i64::from(ms), col)
}

fn time_field_local(base: HostLocalTime, elapsed_ms: i64, col: i64) -> Result<Value, yu_log::Diag> {
    let days = days_from_civil(base.year, base.month, base.day);
    let base_ms = (days * 86_400 + base.hour * 3_600 + base.minute * 60 + base.second) * 1_000
        + base.millisecond;
    time_field_ms(base_ms + elapsed_ms, col)
}

fn time_field_ms(ms: i64, col: i64) -> Result<Value, yu_log::Diag> {
    let secs = ms.div_euclid(1_000);
    let millis = ms.rem_euclid(1_000);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d, wd) = civil_from_days(days);
    let value = match col {
        0 => y,
        1 => m,
        2 => d,
        3 => wd,
        4 => rem / 3600,
        5 => (rem % 3600) / 60,
        6 => rem % 60,
        7 => millis,
        other => {
            return Err(diag::fatal(
                code::rt::SYSVAR_UNIMPLEMENTED,
                Boundary::Script,
                format!("_TIME column {other} outside the manual's 0..7"),
            ))
        }
    };
    Ok(Value::Int(value))
}

fn civil_from_days(z: i64) -> (i64, i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };

    let wd = (days_since_epoch(z) + 4).rem_euclid(7);
    (y, m, d, wd)
}

fn days_since_epoch(z: i64) -> i64 {
    z - 719_468
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn undoc(name: &str) -> yu_log::Diag {
    diag::unimplemented(
        code::rt::SYSVAR_UNIMPLEMENTED,
        Boundary::Script,
        format!(
            "{name}: the project's ycd declares this variable, but the official manual has no page for it (missing source layer 1)\
             => not implemented (DIV-RT-007)"
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gamepad_names_and_legacy_button_numbers_resolve_to_expected_codes() {
        assert_eq!(parse_pad_name("_PAD_UP"), Some(("UP", false)));
        assert_eq!(parse_pad_name("_PADNUM_BUTTON12"), Some(("BUTTON12", true)));
        assert_eq!(parse_pad_name("_KEY_A"), None);
        assert_eq!(pad_code("UP", &[2]), Some(crate::input::pad_dir_code(0, 2)));
        assert_eq!(
            pad_code("LEFT", &[1]),
            Some(crate::input::pad_dir_code(2, 1))
        );
        assert_eq!(
            pad_code("BUTTON", &[1, 3]),
            Some(crate::input::pad_button_code(1, 3))
        );
        assert_eq!(
            pad_code("BUTTON1", &[2]),
            Some(crate::input::pad_button_code(2, 0))
        );
        assert_eq!(
            pad_code("BUTTON32", &[2]),
            Some(crate::input::pad_button_code(2, 31))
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
}
