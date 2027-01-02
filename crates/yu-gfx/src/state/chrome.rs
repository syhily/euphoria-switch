use std::collections::BTreeMap;

use crate::state::node::MenuEntry;

pub struct Chrome {
    pub(super) menu: BTreeMap<Vec<u8>, MenuEntry>,

    pub(super) menu_popup_requests: Vec<(Option<Vec<u8>>, i64)>,

    pub(super) tray: crate::frame::TrayState,
}

impl Chrome {
    pub fn tray_state(&self) -> &crate::frame::TrayState {
        &self.tray
    }
    pub fn take_menu_popup_requests(&mut self) -> Vec<(Option<Vec<u8>>, i64)> {
        std::mem::take(&mut self.menu_popup_requests)
    }
}
