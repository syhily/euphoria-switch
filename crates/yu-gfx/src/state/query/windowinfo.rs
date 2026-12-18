use super::*;
impl GfxState {
    pub(crate) fn query_windowinfo(&self, args: &[ArgValue]) -> Result<Value, Diag> {
        let resolved = self.params.resolve("WINDOWINFO", args);
        let mut flags: BTreeMap<&str, i64> = BTreeMap::new();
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
                        flags.insert(name, v);
                    }
                }
                None => {
                    return Err(error::unimplemented(
                        error::code::ARG_MISSING,
                        format!(
                            "WINDOWINFO slot {} is not in the ysc argument table",
                            r.slot
                        ),
                    ));
                }
            }
        }
        let Some((flag, _)) = single_flag(&flags, "WINDOWINFO")? else {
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
        let window = self.windows.get(&(no as u8));
        if flag == "EXIST" {
            return Ok(Value::Int(i64::from(window.is_some())));
        }
        let Some(window) = window else {
            return Ok(match flag {
                "CAPTION" => Value::Str(Vec::new()),
                "A" | "E" | "X" | "Y" | "SX" | "SY" | "WSX" | "WSY" | "DISPLAYNO"
                | "FULLSCREEN" | "FULLSCREEN2" | "FULLSCREENBUTTON" | "MINIMIZE" | "CLOSEMODE"
                | "MAXMODE" | "MINMODE" | "ACTIVE" => Value::Int(0),
                other => {
                    return Err(error::unimplemented(
                        error::code::INFO_UNSUPPORTED,
                        format!(
                            "WINDOWINFO[{other}] semantics not evidenced (beyond host window state)"
                        ),
                    ));
                }
            });
        };
        Ok(match flag {
            "A" => Value::Int(i64::from(window.alpha)),
            "E" => Value::Int(i64::from(window.visible)),
            "X" => Value::Int(window.x),
            "Y" => Value::Int(window.y),
            "SX" => Value::Int(i64::from(
                window.size.map_or(self.config.viewport.width, |s| s.width),
            )),
            "SY" => Value::Int(i64::from(
                window
                    .size
                    .map_or(self.config.viewport.height, |s| s.height),
            )),

            "WSX" => Value::Int(i64::from(window.outer_size.map_or(
                window.size.map_or(self.config.viewport.width, |s| s.width),
                |s| s.width,
            ))),
            "WSY" => Value::Int(i64::from(
                window.outer_size.map_or(
                    window
                        .size
                        .map_or(self.config.viewport.height, |s| s.height),
                    |s| s.height,
                ),
            )),

            "DISPLAYNO" => Value::Int(window.display_no),

            "FULLSCREEN" => Value::Int(window.fullscreen),
            "FULLSCREEN2" | "FULLSCREENBUTTON" => Value::Int(window.fullscreen_button),

            "MINIMIZE" => Value::Int(i64::from(window.minimized)),

            "CLOSEMODE" => Value::Int(window.close_mode),

            "MAXMODE" => Value::Int(window.max_mode),
            "MINMODE" => Value::Int(window.min_mode),

            "CAPTION" => Value::Str(window.caption.clone()),

            "ACTIVE" => Value::Int(1),
            other => {
                return Err(error::unimplemented(
                    error::code::INFO_UNSUPPORTED,
                    format!(
                        "WINDOWINFO[{other}] semantics not evidenced (beyond host window state)"
                    ),
                ));
            }
        })
    }
}
