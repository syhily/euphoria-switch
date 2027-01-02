use std::collections::BTreeMap;

use crate::frame::WindowState;

pub struct WindowsState {
    pub windows: BTreeMap<u8, WindowState>,

    pub(super) screen_contract_epoch: std::cell::Cell<u64>,

    pub(super) windows_rev: u64,

    pub(super) script_windows_rev: u64,

    pub(super) window_active: bool,

    pub(super) background_exec: bool,

    pub(super) windows_cache: std::cell::RefCell<Option<(u64, Vec<WindowState>)>>,
}

impl WindowsState {
    pub fn invalidate_frame(&self) {
        self.screen_contract_epoch
            .set(self.screen_contract_epoch.get().wrapping_add(1));
    }
    pub fn set_window_host_state(&mut self, no: u8, host: crate::frame::WindowHostState) {
        if let Some(active) = host.active
            && self.window_active != active
        {
            self.window_active = active;
            self.windows_rev = self.windows_rev.wrapping_add(1);
            self.script_windows_rev = self.script_windows_rev.wrapping_add(1);
        }
        if let Some(entry) = self.windows.get_mut(&no) {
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
                self.windows_rev = self.windows_rev.wrapping_add(1);
                self.script_windows_rev = self.script_windows_rev.wrapping_add(1);
            }
        }
    }
    pub fn windows_rev(&self) -> u64 {
        self.windows_rev
    }
    pub fn script_windows_rev(&self) -> u64 {
        self.script_windows_rev
    }
    pub fn windows(&self) -> &std::collections::BTreeMap<u8, WindowState> {
        &self.windows
    }
    pub fn window_active(&self) -> bool {
        self.window_active
    }
    pub fn background_exec(&self) -> bool {
        self.background_exec
    }
}
