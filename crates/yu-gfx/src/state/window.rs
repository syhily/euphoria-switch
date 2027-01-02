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
        let patch = WindowPatch {
            alpha: checked_window_arg("A", a, "the s16 storage range", &mut pending),
            sx: checked_window_arg("SX", sx, "u32", &mut pending),
            sy: checked_window_arg("SY", sy, "u32", &mut pending),
            wsx: checked_window_arg("WSX", wsx, "u32", &mut pending),
            wsy: checked_window_arg("WSY", wsy, "u32", &mut pending),
            cgid,
            caption,
            fullscreen,
            fullscreen_button,
            e,
            x,
            y,
            z,
            max_mode,
            min_mode,
            minimized,
            close_mode,
            maximized,
            active,
            menu_id,
            resize_flag,
            flash,
            flash_time,
        };
        self.apply_window_patch(no as u8, patch);
        if let Some(d) = pending {
            self.push_diag("WINDOW", d);
        }
    }

    fn apply_window_patch(&mut self, no: u8, patch: WindowPatch) {
        let WindowPatch {
            alpha,
            sx,
            sy,
            wsx,
            wsy,
            cgid,
            caption,
            fullscreen,
            fullscreen_button,
            e,
            x,
            y,
            z,
            max_mode,
            min_mode,
            minimized,
            close_mode,
            maximized,
            active,
            menu_id,
            resize_flag,
            flash,
            flash_time,
        } = patch;
        let is_new = !self.windows_state.windows.contains_key(&no);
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
            .entry(no)
            .or_insert_with(|| WindowState::new(no, None));
        if is_new && no != 0 {
            entry.size = Some(SizeU32 {
                width: sx.unwrap_or(128),
                height: sy.unwrap_or(128),
            });
        } else if sx.is_some() || sy.is_some() {
            let cur = entry.size.unwrap_or(SizeU32 {
                width: default_w,
                height: default_h,
            });
            entry.size = Some(SizeU32 {
                width: sx.unwrap_or(cur.width),
                height: sy.unwrap_or(cur.height),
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
        if let Some(v) = minimized {
            entry.minimize = v;
            entry.minimized = v != 0;
            entry.minimize_req = Some(v);
        }
        if let Some(v) = close_mode {
            entry.close_mode = v;
        }
        if let Some(b) = menu_id {
            entry.menu_id = b;
        }
        if let Some(v) = resize_flag {
            entry.resize_enabled = v;
        }
        let logical = entry.size.unwrap_or(SizeU32 {
            width: default_w,
            height: default_h,
        });
        entry.outer_size = outer_size(logical, wsx, wsy).or(entry.outer_size);
        if sx.is_some() || sy.is_some() || wsx.is_some() || wsy.is_some() {
            let cw = sx.or(wsx);
            let ch = sy.or(wsy);
            entry.client_resize_req = Some(match entry.client_resize_req {
                Some((pw, ph)) => (cw.or(pw), ch.or(ph)),
                None => (cw, ch),
            });
        }
        if let Some(v) = maximized {
            entry.maximize_req = Some(v != 0);
        }
        if x.is_some() || y.is_some() {
            entry.pos_req = Some((x.unwrap_or(entry.x), y.unwrap_or(entry.y)));
        }
        if flash.is_some() || flash_time.is_some() {
            entry.flash_req = Some((flash.unwrap_or(0), flash_time.unwrap_or(500)));
        }
        if active == Some(1) && no == 0 {
            entry.focus_req = true;
        }
        self.windows_state.windows_rev = self.windows_state.windows_rev.wrapping_add(1);
        self.windows_state.script_windows_rev = self.windows_state.script_windows_rev.wrapping_add(1);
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

    pub(crate) fn has_child_menu(&self, id: &[u8]) -> bool {
        let mut prefix = id.to_vec();
        prefix.push(b'/');
        self.chrome
            .menu
            .keys()
            .any(|k| k.len() > prefix.len() && k.starts_with(&prefix) && !k[prefix.len()..].contains(&b'/'))
    }
}

struct WindowPatch {
    alpha: Option<i16>,
    sx: Option<u32>,
    sy: Option<u32>,
    wsx: Option<u32>,
    wsy: Option<u32>,
    cgid: Option<Vec<u8>>,
    caption: Option<Vec<u8>>,
    fullscreen: Option<i64>,
    fullscreen_button: Option<i64>,
    e: Option<i64>,
    x: Option<i64>,
    y: Option<i64>,
    z: Option<i64>,
    max_mode: Option<i64>,
    min_mode: Option<i64>,
    minimized: Option<i64>,
    close_mode: Option<i64>,
    maximized: Option<i64>,
    active: Option<i64>,
    menu_id: Option<Vec<u8>>,
    resize_flag: Option<i64>,
    flash: Option<i64>,
    flash_time: Option<i64>,
}

fn checked_window_arg<T: TryFrom<i64>>(
    name: &str,
    value: Option<i64>,
    range: &str,
    pending: &mut Option<Diag>,
) -> Option<T> {
    let v = value?;
    match T::try_from(v) {
        Ok(v) => Some(v),
        Err(_) => {
            *pending = Some(error::recoverable(
                error::code::ARG_TYPE,
                format!("WINDOW[{name}={v}] exceeds {range}"),
            ));
            None
        }
    }
}

fn outer_size(logical: SizeU32, wsx: Option<u32>, wsy: Option<u32>) -> Option<SizeU32> {
    let (w, h) = match (wsx, wsy) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) if logical.width > 0 => (
            w,
            (u64::from(logical.height) * u64::from(w) / u64::from(logical.width)) as u32,
        ),
        (Some(w), None) => (w, logical.height),
        (None, Some(h)) if logical.height > 0 => (
            (u64::from(logical.width) * u64::from(h) / u64::from(logical.height)) as u32,
            h,
        ),
        (None, Some(h)) => (logical.width, h),
        (None, None) => return None,
    };
    Some(SizeU32 { width: w, height: h })
}
