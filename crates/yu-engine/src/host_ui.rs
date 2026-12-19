mod alert;
mod dialog;
mod host_alert_queue;

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::OnceLock;

pub use alert::AlertSeverity;
pub use alert::HOST_DIALOG_ID_BASE;
pub use alert::HostAlert;
pub use alert::MAX_ALERTS;
use alert::*;
pub use dialog::HostDialog;
pub use dialog::HostDialogAnswer;
pub use dialog::HostDialogSource;
pub use dialog::dialogs_json;
pub use host_alert_queue::HostAlertQueue;
pub use yu_vm::dialog::DialogButtons;
pub use yu_vm::dialog::DialogIcon;
use yu_vm::dialog::DialogRequest;

use crate::engine::Engine;
use crate::json::Value;
use crate::json::{self};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BootProgress {
    pub active: bool,

    pub stage: String,

    pub detail: String,
}

fn boot_progress_state() -> &'static Mutex<BootProgress> {
    static STATE: OnceLock<Mutex<BootProgress>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(BootProgress::default()))
}

pub fn report_boot_progress(stage: &str, detail: &str) {
    let mut state = boot_progress_state()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    state.active = true;
    state.stage.clear();
    state.stage.push_str(stage);
    state.detail.clear();
    state.detail.push_str(detail);
}

pub fn finish_boot_progress() {
    let mut state = boot_progress_state()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    state.active = false;
    state.stage.clear();
    state.stage.push_str("ready");
    state.detail.clear();
}

#[must_use]
pub fn boot_progress() -> BootProgress {
    boot_progress_state()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

#[must_use]
pub fn boot_progress_json() -> String {
    let progress = boot_progress();
    let mut map = BTreeMap::new();
    map.insert("active".to_string(), Value::Bool(progress.active));
    map.insert("stage".to_string(), Value::String(progress.stage));
    map.insert("detail".to_string(), Value::String(progress.detail));
    json::to_compact(&Value::Object(map))
}
