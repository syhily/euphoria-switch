use yu_model::event::ArgValue;
use yu_model::value::Value;

use crate::error;
use crate::state::GfxState;
use crate::state::node::MenuEntry;
use crate::state::query::int_arg;

impl GfxState {
    pub(crate) fn dispatch_menu(&mut self, name: &str, args: &[ArgValue]) {
        match name {
            "MENU" => {
                let mut id: Option<Vec<u8>> = None;
                let mut entry = MenuEntry::default();
                for a in args {
                    let Some(pname) = self.script.menu_names.get(usize::from(a.slot)).cloned().flatten() else {
                        self.arg_slot_missing("MENU", a.slot);
                        continue;
                    };
                    match &*pname {
                        "ID" => match &a.value {
                            Value::Str(bytes) => id = Some(bytes.clone()),
                            other => self.arg_type("MENU", &pname, "string", other),
                        },
                        "NAME" => match &a.value {
                            Value::Str(bytes) => entry.name = Some(bytes.clone()),
                            other => self.arg_type("MENU", &pname, "string", other),
                        },
                        "E" => entry.enabled = int_arg(&a.value),
                        "A" => entry.alpha = int_arg(&a.value),
                        "Z" => entry.z = int_arg(&a.value),
                        "CHECK" => entry.check = int_arg(&a.value),
                        "CODE" => entry.code = int_arg(&a.value),
                        other => self.push_diag(
                            "MENU",
                            error::unimplemented(
                                error::code::PARAM_NONVISUAL,
                                format!("MENU argument `{other}` is unclassified"),
                            ),
                        ),
                    }
                }
                let Some(id) = id else {
                    self.push_diag("MENU", error::recoverable(error::code::ARG_MISSING, "MENU missing ID"));
                    return;
                };

                let slot = self.chrome.menu.entry(id).or_default();
                if entry.name.is_some() {
                    slot.name = entry.name;
                }
                if entry.enabled.is_some() {
                    slot.enabled = entry.enabled;
                }
                if entry.alpha.is_some() {
                    slot.alpha = entry.alpha;
                }
                if entry.z.is_some() {
                    slot.z = entry.z;
                }
                if entry.check.is_some() {
                    slot.check = entry.check;
                }
                if entry.code.is_some() {
                    slot.code = entry.code;
                }
            }
            "MENUEND" => {
                for a in args {
                    let Some(pname) = self.script.menu_names.get(usize::from(a.slot)).cloned().flatten() else {
                        continue;
                    };
                    if &*pname == "ID"
                        && let Value::Str(bytes) = &a.value
                    {
                        self.chrome.menu.remove(bytes);
                    }
                }
            }
            "MENUACT" => {
                let names = self.script.params.names_for("MENUACT").map_or(&[][..], |s| s);
                let mut id: Option<Vec<u8>> = None;
                let mut context = 0i64;
                for a in args {
                    let Some(Some(pname)) = names.get(usize::from(a.slot)) else {
                        continue;
                    };
                    match &**pname {
                        "ID" => {
                            if let Value::Str(b) = &a.value {
                                id = Some(b.clone());
                            }
                        }
                        "CONTEXT" => context = int_arg(&a.value).unwrap_or(0),
                        _ => {}
                    }
                }
                self.chrome.menu_popup_requests.push((id, context));
            }
            "TRAY" => {
                let names = self.script.params.names_for("TRAY").map_or(&[][..], |s| s);
                for a in args {
                    let Some(Some(pname)) = names.get(usize::from(a.slot)) else {
                        continue;
                    };
                    match &**pname {
                        "E" => self.chrome.tray.enabled = int_arg(&a.value).unwrap_or(0) != 0,
                        "NAME" => {
                            if let Value::Str(b) = &a.value {
                                self.chrome.tray.name.clone_from(b);
                            }
                        }
                        "ID" => {
                            if let Value::Str(b) = &a.value {
                                self.chrome.tray.icon_id.clone_from(b);
                            }
                        }
                        "MENUID" => {
                            if let Value::Str(b) = &a.value {
                                self.chrome.tray.menu_id.clone_from(b);
                            }
                        }
                        _ => {}
                    }
                }
            }
            other => self.push_diag(
                other,
                error::unimplemented(
                    error::code::COMMAND_UNIMPLEMENTED,
                    "menu domain commands are not wired (MENU* beyond MENU/MENUEND has no host state machine yet)",
                ),
            ),
        }
    }

    pub(crate) fn dispatch(&mut self, name: &str, args: &[ArgValue]) {
        match name {
            "CG" => self.apply_cg(args),
            "CGACT" => self.apply_cgact(args),
            "CGEND" => self.apply_cgend(args),
            "FONT" => self.apply_font(args),

            "CGINFO" | "FONTINFO" => {}
            other => {
                if !self.script.params.known(other) {
                    self.push_diag(
                        other,
                        error::unimplemented(
                            error::code::COMMAND_UNKNOWN,
                            format!(
                                "command `{other}` is not in the project's ysc table; argument names cannot be resolved"
                            ),
                        ),
                    );
                    return;
                }
                self.push_diag(
                    other,
                    error::unimplemented(
                        error::code::COMMAND_UNIMPLEMENTED,
                        "graphics domain command not wired (unused by the first screen)",
                    ),
                );
            }
        }
    }

    pub(crate) fn dispatch_window(&mut self, name: &str, args: &[ArgValue]) {
        match name {
            "TRAY" => self.dispatch_menu("TRAY", args),
            "WINDOW" => self.apply_window(args),
            "WINDOWEND" => self.apply_windowend(args),

            "WINDOWINFO" => {}
            other => {
                if !self.script.params.known(other) {
                    self.push_diag(
                        other,
                        error::unimplemented(
                            error::code::COMMAND_UNKNOWN,
                            format!("window domain command `{other}` is not in the project's ysc table"),
                        ),
                    );
                    return;
                }
                self.push_diag(
                    other,
                    error::unimplemented(error::code::COMMAND_UNIMPLEMENTED, "window domain command not wired"),
                );
            }
        }
    }

    pub(crate) fn dispatch_movie(&mut self, name: &str, args: &[ArgValue]) {
        match name {
            "YMV" => self.apply_ymv(args),
            "YMVEND" => self.apply_ymvend(args),
            "YMVINFO" => {}

            "MOVIE" | "MOVIEEND" | "MOVIEINFO" => {}
            other => {
                if !self.script.params.known(other) {
                    self.push_diag(
                        other,
                        error::unimplemented(
                            error::code::COMMAND_UNKNOWN,
                            format!("movie domain command `{other}` is not in the project's ysc table"),
                        ),
                    );
                    return;
                }
                self.push_diag(
                    other,
                    error::unimplemented(error::code::COMMAND_UNIMPLEMENTED, "movie domain command not wired"),
                );
            }
        }
    }
}

impl GfxState {
    pub(crate) fn apply_system_host_command(&mut self, name: &str, args: &[ArgValue]) {
        match name {
            "TRAY" => self.dispatch_menu("TRAY", args),
            "SYSTEM" => {
                let names: Vec<Option<String>> = self
                    .script
                    .params
                    .names_for("SYSTEM")
                    .map_or(&[][..], |s| s)
                    .iter()
                    .map(|n| n.as_ref().map(|s| s.to_string()))
                    .collect();
                for a in args {
                    let Some(pname_str) = names.get(usize::from(a.slot)).and_then(|n| n.as_deref()) else {
                        continue;
                    };
                    match pname_str {
                        "SX" | "SY" => {
                            if let Value::Int(v) = &a.value
                                && *v > 0
                            {
                                let mut vp = self.config.viewport;
                                if pname_str == "SX" {
                                    vp.width = *v as u32;
                                } else {
                                    vp.height = *v as u32;
                                }
                                self.set_viewport(vp);
                                if let Some(w0) = self.windows_state.windows.get_mut(&0) {
                                    w0.size = Some(crate::layer::SizeU32 {
                                        width: vp.width,
                                        height: vp.height,
                                    });
                                }
                                self.windows_state.windows_rev = self.windows_state.windows_rev.wrapping_add(1);
                            }
                        }
                        "BACKGROUNDEXEC" => {
                            if let Value::Int(v) = &a.value {
                                self.windows_state.background_exec = *v != 0;
                            }
                        }
                        _ => {}
                    }
                }
            }
            "MOUSE" => {
                let names: Vec<Option<String>> = self
                    .script
                    .params
                    .names_for("MOUSE")
                    .map_or(&[][..], |s| s)
                    .iter()
                    .map(|n| n.as_ref().map(|s| s.to_string()))
                    .collect();
                let mut hx: Option<i64> = None;
                let mut hy: Option<i64> = None;
                for a in args {
                    let Some(pname) = names.get(usize::from(a.slot)).and_then(|n| n.as_deref()) else {
                        continue;
                    };
                    match pname {
                        "CURSOR" => {
                            if let Value::Int(v) = &a.value {
                                self.pointer_state.mouse_cursor_kind = *v;
                                self.pointer_state.mouse_cursor_asset.clear();
                                self.pointer_state.custom_cursor_bitmap = None;
                                self.pointer_state.custom_cursor_dirty = true;
                            }
                        }
                        "ID" => {
                            if let Value::Str(b) = &a.value {
                                self.pointer_state.mouse_cursor_asset.clone_from(b);
                            }
                        }
                        "HX" => hx = int_arg(&a.value),
                        "HY" => hy = int_arg(&a.value),
                        "X" => {
                            if let Value::Int(v) = &a.value {
                                self.pointer_state.mouse_warp_req.0 = Some(*v);
                            }
                        }
                        "Y" => {
                            if let Value::Int(v) = &a.value {
                                self.pointer_state.mouse_warp_req.1 = Some(*v);
                            }
                        }
                        _ => {}
                    }
                }
                if hx.is_some() || hy.is_some() {
                    self.pointer_state.mouse_cursor_hotspot =
                        (hx.unwrap_or(0).max(0) as u32, hy.unwrap_or(0).max(0) as u32);
                }
                if self.pointer_state.mouse_cursor_asset.is_empty() {
                    self.pointer_state.custom_cursor_bitmap = None;
                    self.pointer_state.custom_cursor_dirty = true;
                } else {
                    let key = crate::path::normalize(&self.pointer_state.mouse_cursor_asset, None, false).path;
                    let tex = self
                        .tree
                        .nodes
                        .get(&key)
                        .and_then(|node| match &node.layer.texture {
                            crate::layer::TextureRef::Asset(k) => self.assets.resident_assets.shared(k),
                            _ => self.assets.resident_assets.shared(key.as_bytes()),
                        })
                        .or_else(|| self.assets.resident_assets.shared(key.as_bytes()));
                    let mut rgb = None;
                    if let Some(tex) = tex {
                        let (tw, th) = (tex.get().width.max(1), tex.get().height.max(1));
                        let w = tw.min(256);
                        let h = th.min(256);
                        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
                        for y in 0..h {
                            for x in 0..w {
                                let tx = x * tw / w;
                                let ty = y * th / h;
                                let idx = ((ty * tw + tx) as usize) * 4;
                                if idx + 4 <= tex.get().rgba.len() {
                                    rgba.extend_from_slice(&tex.get().rgba[idx..idx + 4]);
                                } else {
                                    rgba.extend_from_slice(&[0, 0, 0, 0]);
                                }
                            }
                        }
                        let hx = self.pointer_state.mouse_cursor_hotspot.0.min(w.saturating_sub(1));
                        let hy = self.pointer_state.mouse_cursor_hotspot.1.min(h.saturating_sub(1));
                        rgb = Some((w, h, rgba, hx, hy));
                    }
                    self.pointer_state.custom_cursor_bitmap = rgb;
                    self.pointer_state.custom_cursor_dirty = true;
                }
            }
            _ => {}
        }
    }
}
