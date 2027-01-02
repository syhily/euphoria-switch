mod args;

use args::WindowArgs;
use yu_diag::Diag;
use yu_model::event::ArgValue;

use crate::error;
use crate::frame::WindowState;
use crate::layer::SizeU32;
use crate::path;
use crate::state::GfxState;
use crate::state::query::int_arg;

impl GfxState {
    pub fn apply_window(&mut self, args: &[ArgValue]) {
        let resolved = self.resolved_owned("WINDOW", args);
        let WindowArgs {
            no,
            cgid,
            caption,
            e,
            a,
            x,
            y,
            sx,
            sy,
            z,
            fullscreen,
            fullscreen_button,
            max_mode,
            min_mode,
            wsx,
            wsy,
            minimized,
            maximized,
            close_mode,
            flash,
            flash_time,
            active,
            menu_id,
            resize_flag,
            unknown,
        } = self.parse_window_args(&resolved);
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
            self.push_diag("WINDOW", error::unimplemented(error::code::WINDOW_UNSUPPORTED, detail));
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
        let is_new = !self.windows_state.windows.contains_key(&(no as u8));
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
            .windows_state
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
            entry.outer_size = Some(SizeU32 { width: cw, height: ch });
        }
        if let Some(v) = minimized {
            entry.minimize = v;
            entry.minimized = v != 0;
            entry.minimize_req = Some(v);
        }
        if let Some(v) = close_mode {
            entry.close_mode = v;
        }
        if sx_u32.is_some() || sy_u32.is_some() || wsx_u32.is_some() || wsy_u32.is_some() {
            let cw = sx_u32.or(wsx_u32);
            let ch = sy_u32.or(wsy_u32);
            entry.client_resize_req = Some(match entry.client_resize_req {
                Some((pw, ph)) => (cw.or(pw), ch.or(ph)),
                None => (cw, ch),
            });
        }
        if let Some(v) = maximized {
            entry.maximize_req = Some(v != 0);
        }
        if x.is_some() || y.is_some() {
            let cx = x.unwrap_or(entry.x);
            let cy = y.unwrap_or(entry.y);
            entry.pos_req = Some((cx, cy));
        }
        if flash.is_some() || flash_time.is_some() {
            entry.flash_req = Some((flash.unwrap_or(0), flash_time.unwrap_or(500)));
        }
        if let Some(v) = active
            && v == 1
            && no == 0
        {
            entry.focus_req = true;
        }
        if let Some(b) = menu_id {
            entry.menu_id = b;
        }
        if let Some(v) = resize_flag {
            entry.resize_enabled = v;
        }

        self.windows_state.windows_rev = self.windows_state.windows_rev.wrapping_add(1);
        self.windows_state.script_windows_rev = self.windows_state.script_windows_rev.wrapping_add(1);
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
        self.windows_state.windows.remove(&(no as u8));
        self.windows_state.windows_rev = self.windows_state.windows_rev.wrapping_add(1);
        self.windows_state.script_windows_rev = self.windows_state.script_windows_rev.wrapping_add(1);
    }

    pub fn set_window_host_state(&mut self, no: u8, host: crate::frame::WindowHostState) {
        if let Some(active) = host.active
            && self.windows_state.window_active != active
        {
            self.windows_state.window_active = active;
            self.windows_state.windows_rev = self.windows_state.windows_rev.wrapping_add(1);
            self.windows_state.script_windows_rev = self.windows_state.script_windows_rev.wrapping_add(1);
        }
        if let Some(entry) = self.windows_state.windows.get_mut(&no) {
            let mut changed = false;
            if let Some(m) = host.minimized
                && entry.minimized != m
            {
                entry.minimized = m;
                entry.minimize = i64::from(m);
                changed = true;
            }
            if let Some(m) = host.maximized
                && entry.maximized != m
            {
                entry.maximized = m;
                changed = true;
            }
            if let Some(f) = host.fullscreen
                && entry.fullscreen != f
            {
                entry.fullscreen = f;
                changed = true;
            }
            if let Some(c) = host.caption
                && entry.caption != c
            {
                entry.caption = c;
                changed = true;
            }
            if let Some(sz) = host.client_size
                && entry.outer_size != Some(sz)
            {
                entry.outer_size = Some(sz);
                changed = true;
            }
            if let Some((x, y)) = host.pos
                && (entry.x != x || entry.y != y)
            {
                entry.x = x;
                entry.y = y;
                changed = true;
            }
            if changed {
                self.windows_state.windows_rev = self.windows_state.windows_rev.wrapping_add(1);
                self.windows_state.script_windows_rev = self.windows_state.script_windows_rev.wrapping_add(1);
            }
        }
    }

    pub fn take_window_host_requests(&mut self, no: u8) -> Vec<crate::frame::WindowState> {
        self.windows_state
            .windows
            .values_mut()
            .filter(|w| no == 255 || w.number == no)
            .filter_map(|entry| {
                let has = entry.minimize_req.is_some()
                    || entry.maximize_req.is_some()
                    || entry.client_resize_req.is_some()
                    || entry.pos_req.is_some()
                    || entry.focus_req
                    || entry.flash_req.is_some();
                if !has {
                    return None;
                }
                let snap = entry.clone();
                entry.minimize_req = None;
                entry.maximize_req = None;
                entry.client_resize_req = None;
                entry.pos_req = None;
                entry.focus_req = false;
                entry.flash_req = None;
                Some(snap)
            })
            .collect()
    }

    pub fn windows_rev(&self) -> u64 {
        self.windows_state.windows_rev
    }

    pub fn script_windows_rev(&self) -> u64 {
        self.windows_state.script_windows_rev
    }

    pub fn windows(&self) -> &std::collections::BTreeMap<u8, WindowState> {
        &self.windows_state.windows
    }

    pub fn window_active(&self) -> bool {
        self.windows_state.window_active
    }

    pub fn background_exec(&self) -> bool {
        self.windows_state.background_exec
    }

    pub fn mouse_cursor_info(&self) -> (i64, &[u8], (u32, u32)) {
        (
            self.pointer_state.mouse_cursor_kind,
            &self.pointer_state.mouse_cursor_asset,
            self.pointer_state.mouse_cursor_hotspot,
        )
    }

    pub fn take_mouse_warp(&mut self) -> (Option<i64>, Option<i64>) {
        std::mem::take(&mut self.pointer_state.mouse_warp_req)
    }

    pub fn custom_cursor_snapshot(&self) -> Option<(u32, u32, Vec<u8>, u32, u32)> {
        self.pointer_state.custom_cursor_bitmap.clone()
    }

    pub fn custom_cursor_dirty(&self) -> bool {
        self.pointer_state.custom_cursor_dirty
    }

    pub fn clear_custom_cursor_dirty(&mut self) {
        self.pointer_state.custom_cursor_dirty = false;
    }

    pub fn tray_state(&self) -> &crate::frame::TrayState {
        &self.chrome.tray
    }

    pub fn menu_items_for(&self, root_id: &[u8]) -> Vec<crate::frame::MenuItemInfo> {
        let prefix = if root_id.ends_with(b"/") {
            root_id.to_vec()
        } else {
            let mut p = root_id.to_vec();
            p.push(b'/');
            p
        };
        let mut items: Vec<crate::frame::MenuItemInfo> = self
            .chrome
            .menu
            .iter()
            .filter(|(id, _)| {
                id.as_slice() != root_id && id.starts_with(prefix.as_slice()) && {
                    let rest = &id[prefix.len()..];
                    !rest.contains(&b'/')
                }
            })
            .map(|(id, e)| {
                let name = e.name.clone().unwrap_or_default();
                crate::frame::MenuItemInfo {
                    id: id.clone(),
                    z: e.z.unwrap_or(0),
                    is_separator: name.is_empty(),
                    enabled: e.enabled.unwrap_or(1) != 0,
                    check: e.check.unwrap_or(0) != 0,
                    code: e.code.unwrap_or(0),
                    has_children: self.has_child_menu(id),
                    name,
                }
            })
            .collect();
        items.sort_by_key(|i| (i.z, i.id.clone()));
        items
    }

    pub fn take_menu_popup_requests(&mut self) -> Vec<(Option<Vec<u8>>, i64)> {
        std::mem::take(&mut self.chrome.menu_popup_requests)
    }

    pub(crate) fn has_child_menu(&self, id: &[u8]) -> bool {
        let mut prefix = id.to_vec();
        prefix.push(b'/');
        self.chrome
            .menu
            .keys()
            .any(|k| k.len() > prefix.len() && k.starts_with(&prefix) && !k[prefix.len()..].contains(&b'/'))
    }
}
