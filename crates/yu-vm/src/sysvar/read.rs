use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::value::Value;
use yu_model::value::VarRef;

use crate::sysvar::param_index;
use crate::sysvar::read_button;
use crate::sysvar::time_field;
use crate::sysvar::time_field_local;
use crate::sysvar::undoc;
use crate::vm::ExecState;
use crate::vm::Vm;

#[inline]
pub fn read(vm: &Vm, st: &ExecState, var: VarRef, indices: &[i64]) -> Result<Value, yu_diag::Diag> {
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
    if indices.is_empty() {
        match var.id {
            48 => return Ok(Value::Int(st.loops.last().map_or(0, |l| l.counter))),
            49 => return Ok(Value::Int(999)),
            11 => return Ok(Value::Int(vm.debug_mode() as i64)),
            9 => return Ok(Value::Int(vm.media_readonly() as i64)),
            4 => return Ok(Value::Int(vm.os_sound() as i64)),
            66 => return Ok(Value::Int(vm.engine_version() as i64 * 1000)),
            73 => return Ok(Value::Int(vm.screen().0 as i64)),
            74 => return Ok(Value::Int(vm.screen().1 as i64)),
            72 => return Ok(Value::Int(vm.screen_color() as i64)),
            71 => return Ok(Value::Int(vm.dx_mode() as i64)),
            101 => return Ok(Value::Int(0)),
            90 => return Ok(Value::Int(vm.menu_code())),
            82 => return Ok(Value::Int(vm.text_total())),
            _ => {}
        }
    }

    match name {
        "_LC" => Ok(Value::Int(st.loops.last().map_or(0, |l| l.counter))),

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
                    frame.args[n].as_ref().and_then(|v| v.as_f64()).unwrap_or(0.0),
                )),
                _ => Ok(frame.args[n].clone().unwrap_or_else(|| Value::Str(Vec::new()))),
            }
        }
        "_PFLG" => {
            let n = param_index(indices)?;
            Ok(Value::Int(st.frames.last().map_or(0, |f| f.arg_flags[n] as i64)))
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
                    frame.ret[n].as_ref().and_then(|v| v.as_f64()).unwrap_or(0.0),
                )),
                _ => Ok(frame.ret[n].clone().unwrap_or_else(|| Value::Str(Vec::new()))),
            }
        }
        "_RFLG" => {
            let n = param_index(indices)?;
            Ok(Value::Int(st.frames.last().map_or(0, |f| f.ret_flags[n] as i64)))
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
                    ));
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
            Ok(Value::Str(vm.argv().get(n as usize).cloned().unwrap_or_default()))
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
                    format!(
                        "{name}: the host did not inject a path (A2: the kernel does not guess filesystem layouts; DIV-RT-010)"
                    ),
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
                .map_or(0, |code| vm.input().count_code(code));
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
                    Ok(Value::Int(yu_model::input::pad_dir_code(dir, *n)))
                }
                ("PAD_BUTTON", [n, m]) => Ok(Value::Int(yu_model::input::pad_button_code(*n, *m))),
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
            Ok(Value::Int(vm.window_exec(name.rsplit('_').next().unwrap_or(""))))
        }

        "_WINDOW_INIT_POS" => Ok(Value::Int(vm.window_init_pos())),

        "_SAVE_PATH_TYPE" => Ok(Value::Int(vm.save_path_type())),

        "_RET" => Ok(Value::Int(999)),

        _ => Err(undoc(name)),
    }
}
