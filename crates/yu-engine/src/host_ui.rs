use std::sync::Mutex;
use std::sync::OnceLock;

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
