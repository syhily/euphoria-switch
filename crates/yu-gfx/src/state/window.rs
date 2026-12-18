use super::*;
impl GfxState {
    pub fn apply_window(&mut self, args: &[ArgValue]) {
        let resolved = self.resolved_owned("WINDOW", args);
        let mut no: Option<i64> = None;
        let mut cgid: Option<Vec<u8>> = None;
        let mut caption: Option<Vec<u8>> = None;
        let mut e: Option<i64> = None;
        let mut a: Option<i64> = None;
        let mut x: Option<i64> = None;
        let mut y: Option<i64> = None;
        let mut sx: Option<i64> = None;
        let mut sy: Option<i64> = None;
        let mut z: Option<i64> = None;
        let mut fullscreen: Option<i64> = None;
        let mut fullscreen_button: Option<i64> = None;
        let mut max_mode: Option<i64> = None;
        let mut min_mode: Option<i64> = None;
        let mut wsx: Option<i64> = None;
        let mut wsy: Option<i64> = None;
        let mut minimized: Option<i64> = None;
        let mut close_mode: Option<i64> = None;
        let mut unknown: Vec<String> = Vec::new();
        for r in resolved {
            let Some(name) = r.name.as_deref() else {
                self.arg_slot_missing("WINDOW", r.slot);
                continue;
            };
            match name {
                "NO" => match int_arg(&r.value) {
                    Some(n) => no = Some(n),
                    None => self.arg_type("WINDOW", name, "integer", &r.value),
                },
                "CGID" => match &r.value {
                    Value::Str(b) => cgid = Some(b.clone()),
                    _ => self.arg_type("WINDOW", name, "string", &r.value),
                },
                "E" => match int_arg(&r.value) {
                    Some(n) => e = Some(n),
                    None => self.arg_type("WINDOW", name, "integer", &r.value),
                },
                "A" => match int_arg(&r.value) {
                    Some(n) => a = Some(n),
                    None => self.arg_type("WINDOW", name, "integer", &r.value),
                },
                "X" => x = int_arg(&r.value),
                "Y" => y = int_arg(&r.value),
                "SX" => sx = int_arg(&r.value),
                "SY" => sy = int_arg(&r.value),
                "Z" => z = int_arg(&r.value),

                "CAPTION" => match &r.value {
                    Value::Str(b) => {
                        caption = Some(if b.is_empty() {
                            b" ".to_vec()
                        } else {
                            b.clone()
                        });
                    }
                    _ => self.arg_type("WINDOW", name, "string", &r.value),
                },
                "FULLSCREEN" => fullscreen = int_arg(&r.value),
                "FULLSCREENBUTTON" => fullscreen_button = int_arg(&r.value),

                "MINIMIZE" => minimized = int_arg(&r.value),

                "CLOSEMODE" => close_mode = int_arg(&r.value),

                "ACTIVE" => {}

                "MAXMODE" => max_mode = int_arg(&r.value),
                "MINMODE" => min_mode = int_arg(&r.value),

                "WSX" => wsx = int_arg(&r.value),
                "WSY" => wsy = int_arg(&r.value),
                "FLASH" | "FLASHTIME" | "MENUID" | "REGIONID" | "DRAGID" | "RESIZE"
                | "MAXIMIZE" => {}
                other => unknown.push(other.to_string()),
            }
        }
        let no = no.unwrap_or(0);
        if !(0..=3).contains(&no) {
            self.push_diag(
                "WINDOW",
                error::recoverable(
                    error::code::WINDOW_UNSUPPORTED,
                    format!("WINDOW[NO={no}] outside the manual's 0..3"),
                ),
            );
            return;
        }
        if !unknown.is_empty() {
            let detail = format!("unclassified window argument: {}", unknown.join(","));
            self.push_diag(
                "WINDOW",
                error::unimplemented(error::code::WINDOW_UNSUPPORTED, detail),
            );
        }
        let mut pending: Option<Diag> = None;
        let alpha = match a {
            Some(v) => match i16::try_from(v) {
                Ok(v) => Some(v),
                Err(_) => {
                    pending = Some(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("WINDOW[A={v}] exceeds the s16 storage range"),
                    ));
                    None
                }
            },
            None => None,
        };
        let sx_u32 = match sx {
            Some(w) => match u32::try_from(w) {
                Ok(w) => Some(w),
                Err(_) => {
                    pending = Some(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("WINDOW[SX={w}] exceeds u32"),
                    ));
                    None
                }
            },
            None => None,
        };
        let sy_u32 = match sy {
            Some(h) => match u32::try_from(h) {
                Ok(h) => Some(h),
                Err(_) => {
                    pending = Some(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("WINDOW[SY={h}] exceeds u32"),
                    ));
                    None
                }
            },
            None => None,
        };
        let wsx_u32 = match wsx {
            Some(w) => match u32::try_from(w) {
                Ok(w) => Some(w),
                Err(_) => {
                    pending = Some(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("WINDOW[WSX={w}] exceeds u32"),
                    ));
                    None
                }
            },
            None => None,
        };
        let wsy_u32 = match wsy {
            Some(h) => match u32::try_from(h) {
                Ok(h) => Some(h),
                Err(_) => {
                    pending = Some(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("WINDOW[WSY={h}] exceeds u32"),
                    ));
                    None
                }
            },
            None => None,
        };
        let is_new = !self.windows.contains_key(&(no as u8));
        let default_w = if is_new && no != 0 {
            128
        } else {
            self.config.viewport.width
        };
        let default_h = if is_new && no != 0 {
            128
        } else {
            self.config.viewport.height
        };
        let entry = self
            .windows
            .entry(no as u8)
            .or_insert_with(|| WindowState::new(no as u8, None));
        if is_new && no != 0 {
            entry.size = Some(SizeU32 {
                width: sx_u32.unwrap_or(128),
                height: sy_u32.unwrap_or(128),
            });
        } else if sx_u32.is_some() || sy_u32.is_some() {
            let cur = entry.size.unwrap_or(SizeU32 {
                width: default_w,
                height: default_h,
            });
            entry.size = Some(SizeU32 {
                width: sx_u32.unwrap_or(cur.width),
                height: sy_u32.unwrap_or(cur.height),
            });
        }
        if let Some(b) = cgid {
            entry.layer_set = if b.is_empty() {
                None
            } else {
                Some(path::normalize(&b, None, b.ends_with(b"/")).path)
            };
        }
        if let Some(b) = caption {
            entry.caption = b;
        }
        if let Some(v) = fullscreen {
            entry.fullscreen = v;
        }
        if let Some(v) = fullscreen_button {
            entry.fullscreen_button = v;
        }
        if let Some(v) = alpha {
            entry.alpha = v;
        }
        if let Some(v) = e {
            entry.visible = v != 0;
        }
        if let Some(v) = x {
            entry.x = v;
        }
        if let Some(v) = y {
            entry.y = v;
        }
        if let Some(v) = z {
            entry.z = v;
        }
        if let Some(v) = max_mode {
            entry.max_mode = v;
        }
        if let Some(v) = min_mode {
            entry.min_mode = v;
        }
        if wsx_u32.is_some() || wsy_u32.is_some() {
            let logical = entry.size.unwrap_or(SizeU32 {
                width: default_w,
                height: default_h,
            });
            let (cw, ch) = match (wsx_u32, wsy_u32) {
                (Some(w), Some(h)) => (w, h),
                (Some(w), None) => {
                    let h = if logical.width > 0 {
                        (u64::from(logical.height) * u64::from(w) / u64::from(logical.width)) as u32
                    } else {
                        logical.height
                    };
                    (w, h)
                }
                (None, Some(h)) => {
                    let w = if logical.height > 0 {
                        (u64::from(logical.width) * u64::from(h) / u64::from(logical.height)) as u32
                    } else {
                        logical.width
                    };
                    (w, h)
                }
                (None, None) => unreachable!(),
            };
            entry.outer_size = Some(SizeU32 {
                width: cw,
                height: ch,
            });
        }
        if let Some(v) = minimized {
            entry.minimized = v != 0;
        }
        if let Some(v) = close_mode {
            entry.close_mode = v;
        }

        self.windows_rev = self.windows_rev.wrapping_add(1);
        if let Some(d) = pending {
            self.push_diag("WINDOW", d);
        }
    }

    pub(crate) fn apply_windowend(&mut self, args: &[ArgValue]) {
        let resolved = self.resolved_owned("WINDOWEND", args);
        let mut no: Option<i64> = None;
        for r in resolved {
            let Some(name) = r.name.as_deref() else {
                self.arg_slot_missing("WINDOWEND", r.slot);
                continue;
            };
            if name == "NO" {
                no = int_arg(&r.value);
            }
        }
        let no = no.unwrap_or(0);
        if no == 0 {
            self.push_diag(
                "WINDOWEND",
                error::recoverable(
                    error::code::WINDOW_UNSUPPORTED,
                    "WINDOWEND cannot delete the main window (manual window/windowend.html)",
                ),
            );
            return;
        }
        if !(1..=3).contains(&no) {
            self.push_diag(
                "WINDOWEND",
                error::recoverable(
                    error::code::WINDOW_UNSUPPORTED,
                    format!("WINDOWEND[NO={no}] outside the manual's 1..3"),
                ),
            );
            return;
        }
        self.windows.remove(&(no as u8));
        self.windows_rev = self.windows_rev.wrapping_add(1);
    }
}
