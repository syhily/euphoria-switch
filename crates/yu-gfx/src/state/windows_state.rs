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
