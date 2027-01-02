use yu_diag::Diag;
use yu_model::event::ArgValue;
use yu_model::value::Value;

use crate::error;
use crate::state::GfxState;
use crate::state::dispatch::arg_type_diag;
use crate::state::query::int_arg;

impl GfxState {
    pub(crate) fn query_windowinfo(&self, args: &[ArgValue]) -> Result<Value, Diag> {
        let resolved = self.script.params.resolve("WINDOWINFO", args);
        let mut flags: smallvec::SmallVec<[(&str, i64); 2]> = smallvec::SmallVec::new();
        let mut no: Option<i64> = None;
        for r in resolved {
            match r.name {
                Some("LET") => {}
                Some("NO") => no = int_arg(r.value),
                Some(name) => {
                    let Some(v) = int_arg(r.value) else {
                        return Err(arg_type_diag("WINDOWINFO", name, "integer"));
                    };
                    if v != 0 {
                        if let Some(slot) = flags.iter_mut().find(|(k, _)| *k == name) {
                            slot.1 = v;
                        } else {
                            flags.push((name, v));
                        }
                    }
                }
                None => {
                    return Err(error::unimplemented(
                        error::code::ARG_MISSING,
                        format!("WINDOWINFO slot {} is not in the ysc argument table", r.slot),
                    ));
                }
            }
        }
        if flags.len() > 1 {
            return Err(error::unimplemented(
                error::code::INFO_MULTI,
                format!(
                    "WINDOWINFO sets {} query fields at once; multi-field LET write-back order is not evidenced",
                    flags.len()
                ),
            ));
        }
        let Some(&(flag, _)) = flags.first() else {
            return Err(error::unimplemented(
                error::code::INFO_MULTI,
                "WINDOWINFO given no query field",
            ));
        };

        let no = no.unwrap_or(0);

        if !(0..=3).contains(&no) {
            return Err(error::unimplemented(
                error::code::INFO_UNSUPPORTED,
                format!("WINDOWINFO[NO={no}] outside the manual's 0..3"),
            ));
        }
        let window = self.windows_state.windows.get(&(no as u8));
        if flag == "EXIST" {
            return Ok(Value::Int(i64::from(window.is_some())));
        }
        let Some(window) = window else {
            return Ok(match flag {
                "CAPTION" => Value::Str(Vec::new()),
                "A" | "E" | "X" | "Y" | "SX" | "SY" | "WSX" | "WSY" | "DISPLAYNO" | "FULLSCREEN" | "FULLSCREEN2"
                | "MINIMIZE" | "CLOSEMODE" | "MAXMODE" | "MINMODE" | "ACTIVE" => Value::Int(0),
                other => {
                    return Err(error::unimplemented(
                        error::code::INFO_UNSUPPORTED,
                        format!("WINDOWINFO[{other}] semantics not evidenced (beyond host window state)"),
                    ));
                }
            });
        };
        Ok(match flag {
            "A" => Value::Int(i64::from(window.alpha)),
            "E" => Value::Int(i64::from(window.visible)),
            "X" => Value::Int(window.x),
            "Y" => Value::Int(window.y),
            "SX" => Value::Int(i64::from(window.size.map_or(self.config.viewport.width, |s| s.width))),
            "SY" => Value::Int(i64::from(window.size.map_or(self.config.viewport.height, |s| s.height))),

            "WSX" => Value::Int(i64::from(window.outer_size.map_or_else(
                || window.size.map_or(self.config.viewport.width, |s| s.width),
                |s| s.width,
            ))),
            "WSY" => Value::Int(i64::from(window.outer_size.map_or_else(
                || window.size.map_or(self.config.viewport.height, |s| s.height),
                |s| s.height,
            ))),

            "DISPLAYNO" => Value::Int(window.display_no),

            "FULLSCREEN" => Value::Int(window.fullscreen),
            "FULLSCREEN2" => Value::Int(i64::from(window.maximized) | i64::from(window.fullscreen_button != 0)),

            "MINIMIZE" => Value::Int(i64::from(window.minimized)),

            "CLOSEMODE" => Value::Int(window.close_mode),

            "MAXMODE" => Value::Int(window.max_mode),
            "MINMODE" => Value::Int(window.min_mode),
            "Z" => Value::Int(window.z),

            "CAPTION" => Value::Str(window.caption.clone()),

            "ACTIVE" => Value::Int(i64::from(self.windows_state.window_active)),
            other => {
                return Err(error::unimplemented(
                    error::code::INFO_UNSUPPORTED,
                    format!("WINDOWINFO[{other}] semantics not evidenced (beyond host window state)"),
                ));
            }
        })
    }
}

impl GfxState {
    pub(crate) fn query_menuinfo(&self, args: &[ArgValue]) -> Result<Value, Diag> {
        let resolved = self.script.params.resolve("MENUINFO", args);
        let mut id: Option<Vec<u8>> = None;
        let mut flag: Option<&str> = None;
        for r in resolved {
            match r.name {
                Some("LET") => {}
                Some("ID") => {
                    if let Value::Str(b) = r.value {
                        id = Some(b.clone());
                    }
                }
                Some(name) => {
                    if int_arg(r.value).unwrap_or(0) != 0 {
                        flag = Some(name);
                    }
                }
                None => {}
            }
        }
        let key = id.unwrap_or_default();
        let entry = self.chrome.menu.get(&key);
        if flag == Some("EXIST") {
            return Ok(Value::Int(i64::from(entry.is_some())));
        }
        let Some(entry) = entry else {
            return Ok(match flag {
                Some("NAME") => Value::Str(Vec::new()),
                _ => Value::Int(0),
            });
        };
        Ok(match flag {
            Some("NAME") => Value::Str(entry.name.clone().unwrap_or_default()),
            Some("Z") => Value::Int(entry.z.unwrap_or(0)),
            Some("E") => Value::Int(entry.enabled.unwrap_or(1)),
            Some("A") => Value::Int(entry.alpha.unwrap_or(256)),
            Some("CHECK") => Value::Int(entry.check.unwrap_or(0)),
            Some("CODE") => Value::Int(entry.code.unwrap_or(0)),
            _ => Value::Int(0),
        })
    }
}
