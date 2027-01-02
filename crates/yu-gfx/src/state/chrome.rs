use std::collections::BTreeMap;

use crate::state::node::MenuEntry;

pub(super) struct Chrome {
    pub(super) menu: BTreeMap<Vec<u8>, MenuEntry>,

    pub(super) menu_popup_requests: Vec<(Option<Vec<u8>>, i64)>,

    pub(super) tray: crate::frame::TrayState,
}
