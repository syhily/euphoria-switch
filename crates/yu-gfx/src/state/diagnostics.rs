use std::collections::BTreeMap;

use crate::error;

pub struct Diagnostics {
    pub diags: BTreeMap<std::rc::Rc<(String, String, String)>, error::FrameDiag>,

    pub(super) last_diag_key: Option<std::rc::Rc<(String, String, String)>>,

    pub(super) diags_rev: u64,

    pub(super) diags_cache: std::cell::RefCell<Option<(u64, Vec<error::FrameDiag>)>>,
}

impl Diagnostics {
    pub fn diagnostics(&self) -> Vec<error::FrameDiag> {
        self.diags.values().cloned().collect()
    }
}
