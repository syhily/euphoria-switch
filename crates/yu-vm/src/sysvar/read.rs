use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::value::Value;
use yu_model::value::VarRef;

use crate::sysvar::SysvarKind;
use crate::sysvar::kind_of;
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
    let kind = vm.sysvar_kind(var.id).unwrap_or_else(|| kind_of(name));
    match kind {
        SysvarKind::Lc => Ok(Value::Int(st.loops.last().map_or(0, |l| l.counter))),

        SysvarKind::PInt | SysvarKind::PFlt | SysvarKind::PStr => {
            let n = param_index(indices)?;
            let frame = st.frames.last().ok_or_else(|| {
                diag::fatal(
                    code::rt::INTERNAL,
                    Boundary::Script,
                    "reading _PINT/_PFLT/_PSTR with no call frame",
                )
            })?;
            match kind {
                SysvarKind::PInt => Ok(frame.args[n].clone().unwrap_or(Value::Int(0))),
                SysvarKind::PFlt => Ok(Value::Float(
                    frame.args[n].as_ref().and_then(|v| v.as_f64()).unwrap_or(0.0),
                )),
                _ => Ok(frame.args[n].clone().unwrap_or_else(|| Value::Str(Vec::new()))),
            }
        }
        SysvarKind::PFlg => {
            let n = param_index(indices)?;
            Ok(Value::Int(st.frames.last().map_or(0, |f| f.arg_flags[n] as i64)))
        }
        SysvarKind::RInt | SysvarKind::RFlt | SysvarKind::RStr => {
            let n = param_index(indices)?;
            let frame = st.frames.last().ok_or_else(|| {
                diag::fatal(
                    code::rt::INTERNAL,
                    Boundary::Script,
                    "reading _RINT/_RFLT/_RSTR with no call frame",
                )
            })?;
            match kind {
                SysvarKind::RInt => Ok(frame.ret[n].clone().unwrap_or(Value::Int(0))),
                SysvarKind::RFlt => Ok(Value::Float(
                    frame.ret[n].as_ref().and_then(|v| v.as_f64()).unwrap_or(0.0),
                )),
                _ => Ok(frame.ret[n].clone().unwrap_or_else(|| Value::Str(Vec::new()))),
            }
        }
        SysvarKind::RFlg => {
            let n = param_index(indices)?;
            Ok(Value::Int(st.frames.last().map_or(0, |f| f.ret_flags[n] as i64)))
        }

        SysvarKind::TInt | SysvarKind::TFlt | SysvarKind::TStr => {
            let n = param_index(indices)?;
            match kind {
                SysvarKind::TInt => Ok(Value::Int(st.task_ints[n])),
                SysvarKind::TFlt => Ok(Value::Float(st.task_floats[n])),
                _ => Ok(Value::Str(st.task_strs[n].clone())),
            }
        }

        SysvarKind::Chr => {
            let [v] = indices else {
                return Err(diag::unimplemented(
                    code::rt::SYSVAR_UNIMPLEMENTED,
                    Boundary::Script,
                    "_CHR needs 1 index (the byte value); no manual page (DIV-RT-007)".to_string(),
                ));
            };
            Ok(Value::Str(vec![(*v & 0xff) as u8]))
        }

        SysvarKind::Undoc => Err(undoc(name)),

        SysvarKind::Time => {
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
            match vm.clock.local_time() {
                Some(base) => {
                    let elapsed = if row == 0 {
                        vm.clock.now_ms().wrapping_sub(vm.clock.start_ms()) as i64
                    } else {
                        0
                    };
                    time_field_local(base, elapsed, col)
                }
                None => {
                    let base = if row == 0 {
                        vm.clock.now_ms()
                    } else {
                        vm.clock.start_ms()
                    };
                    time_field(base, col)
                }
            }
        }

        SysvarKind::OsTime => {
            let idx = indices.first().copied().unwrap_or(0);
            match idx {
                1 => Ok(Value::Int(vm.clock.now_ms().wrapping_sub(vm.clock.start_ms()) as i64)),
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

        SysvarKind::Pai => Ok(Value::Float(std::f64::consts::PI)),

        SysvarKind::Debugmode => Ok(Value::Int(0)),

        SysvarKind::SystemVersion => Ok(Value::Int(vm.engine_version() as i64 * 1000)),

        SysvarKind::ScreenSizeX => Ok(Value::Int(vm.screens.screen().0 as i64)),
        SysvarKind::ScreenSizeY => Ok(Value::Int(vm.screens.screen().1 as i64)),

        SysvarKind::MediaReadonly => Ok(Value::Int(0)),
        SysvarKind::OsSound => Ok(Value::Int(1)),

        SysvarKind::ScreenColor => Ok(Value::Int(32)),

        SysvarKind::Dxmode => Ok(Value::Int(0)),

        SysvarKind::Argc => Ok(Value::Int(vm.env.argv().len() as i64)),
        SysvarKind::Argv => {
            let n = indices.first().copied().unwrap_or(0);
            if n < 0 {
                return Ok(Value::Str(Vec::new()));
            }
            Ok(Value::Str(vm.env.argv().get(n as usize).cloned().unwrap_or_default()))
        }

        SysvarKind::Path => {
            let p = vm.env.host_paths();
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

        SysvarKind::PadNumber => Ok(Value::Int(0)),

        SysvarKind::Button => read_button(vm, name, indices, var.id),

        SysvarKind::NumCount => {
            let count = vm
                .inputs
                .binding()
                .count_code_of_id(var.id)
                .map_or(0, |code| vm.inputs.input().count_code(code));
            Ok(Value::Int(count))
        }

        SysvarKind::Inp => {
            let idx = indices.first().copied().unwrap_or(0);
            vm.inputs.input().inp(idx).map(Value::Int)
        }

        SysvarKind::Keylast => Ok(Value::Int(vm.inputs.input().keylast())),
        SysvarKind::Mouselast => Ok(Value::Int(vm.inputs.input().mouselast())),

        SysvarKind::Code => {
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
                    let default = vm.inputs.binding().code_of_id(var.id).ok_or_else(|| {
                        diag::fatal(
                            code::rt::SYSVAR_UNIMPLEMENTED,
                            Boundary::Script,
                            format!("{name}: the project's ycd declares this code variable, but the engine button-code table has no such name"),
                        )
                    })?;
                    Ok(Value::Int(vm.inputs.input().code_value(var.id, default)))
                }
                _ => Err(diag::fatal(
                    code::rt::SYSVAR_UNIMPLEMENTED,
                    Boundary::Script,
                    format!("{name}: index shape mismatch (scalar or [n]/[n,m])"),
                )),
            }
        }

        SysvarKind::Text => Ok(Value::Str(vm.script_text.current_text())),

        SysvarKind::TextFlag => Ok(Value::Str(vm.script_text.text_flags())),

        SysvarKind::TextNum => Ok(Value::Int(vm.script_text.text_total())),

        SysvarKind::Menucode => Ok(Value::Int(vm.screens.menu_code())),

        SysvarKind::WindowExec => Ok(Value::Int(
            vm.settings.window_exec(name.rsplit('_').next().unwrap_or("")),
        )),

        SysvarKind::WindowInitPos => Ok(Value::Int(vm.env.window_init_pos())),

        SysvarKind::SavePathType => Ok(Value::Int(vm.env.save_path_type())),

        SysvarKind::Ret => Ok(Value::Int(999)),
    }
}
