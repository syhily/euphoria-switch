use std::collections::BTreeSet;

use crate::host_ui::AlertSeverity;
use crate::host_ui::DialogButtons;
use crate::host_ui::DialogIcon;
use crate::host_ui::HOST_DIALOG_ID_BASE;
use crate::host_ui::HostAlert;
use crate::host_ui::HostDialog;
use crate::host_ui::HostDialogSource;
use crate::host_ui::MAX_ALERTS;
use crate::host_ui::alert::diag_detail;
use crate::host_ui::alert::format_loc;

#[derive(Debug)]
pub struct HostAlertQueue {
    pub(super) next_id: u64,
    pub(super) alerts: Vec<HostAlert>,

    pub(super) seen: BTreeSet<(String, String, String)>,
}

impl Default for HostAlertQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl HostAlertQueue {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            next_id: 1,
            alerts: Vec::new(),
            seen: BTreeSet::new(),
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.alerts.is_empty()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.alerts.len()
    }

    #[must_use]
    pub fn alerts(&self) -> &[HostAlert] {
        &self.alerts
    }

    pub fn clear(&mut self) {
        self.alerts.clear();
        self.seen.clear();
        self.next_id = 1;
    }

    pub(super) fn push(&mut self, mut alert: HostAlert) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        alert.id = id;
        self.alerts.push(alert);
        id
    }

    pub fn ingest_diag(&mut self, diag: &yu_diag::Diag) -> u64 {
        let Some(severity) = AlertSeverity::from_diag(diag.severity) else {
            return 0;
        };
        debug_assert!(
            severity.is_modal(),
            "non-crash-level diagnostics must not enter the user-visible queue"
        );
        if !severity.is_modal() {
            return 0;
        }
        let location = format_loc(&diag.where_);
        let key = (diag.code.to_string(), location.clone(), diag.detail.clone());
        if !self.seen.insert(key) {
            return 0;
        }
        if self.alerts.len() >= MAX_ALERTS && severity < AlertSeverity::Fatal {
            return 0;
        }
        let text = if diag.detail.is_empty() {
            diag.code.to_string()
        } else {
            diag.detail.clone()
        };
        let mut alert = HostAlert::new(severity, "YU-RIS Debug Info", text, diag.code.to_string(), "engine");
        alert.location = location;
        alert.detail = diag_detail(diag);
        self.push(alert)
    }

    pub fn ingest_script_error(&mut self, error: &str) -> u64 {
        let key = ("script.error".to_string(), String::new(), error.to_string());
        if !self.seen.insert(key) {
            return 0;
        }
        if self.alerts.len() >= MAX_ALERTS {
            return 0;
        }
        let mut alert = HostAlert::new(
            AlertSeverity::Error,
            "YU-RIS Debug Info",
            error,
            "script.error",
            "script",
        );
        alert.detail = error.to_string();
        self.push(alert)
    }

    pub fn push_runtime_error(&mut self, message: &str) -> u64 {
        let mut alert = HostAlert::new(
            AlertSeverity::Error,
            "Runtime error",
            if message.is_empty() {
                "kernel run failed"
            } else {
                message
            },
            "host.runtime",
            "host",
        );
        alert.detail = message.to_string();
        self.push(alert)
    }

    pub fn push_panic(&mut self, message: &str, location: &str, backtrace: &str) -> u64 {
        let mut alert = HostAlert::new(
            AlertSeverity::Fatal,
            "Kernel panic",
            if message.is_empty() {
                "kernel terminated abnormally"
            } else {
                message
            },
            "host.panic",
            "panic",
        );
        alert.location = location.to_string();
        alert.detail = if backtrace.is_empty() {
            format!("panic at {location}")
        } else {
            format!("panic at {location}\n{backtrace}")
        };
        self.push(alert)
    }

    pub fn push_boot_error(&mut self, message: &str) -> u64 {
        let mut alert = HostAlert::new(
            AlertSeverity::Error,
            "Startup failed",
            if message.is_empty() {
                "the kernel returned no failure reason"
            } else {
                message
            },
            "host.boot",
            "boot",
        );
        alert.detail = message.to_string();
        self.push(alert)
    }

    pub fn dismiss(&mut self, id: u64) -> bool {
        let before = self.alerts.len();
        self.alerts.retain(|alert| alert.id != id);
        before != self.alerts.len()
    }

    #[must_use]
    pub fn dialogs(&self) -> Vec<HostDialog> {
        self.alerts
            .iter()
            .map(|alert| {
                let mut text = alert.text.clone();
                if !alert.detail.is_empty() && alert.detail != alert.text {
                    text.push_str("\n\n");
                    text.push_str(&alert.detail);
                }
                HostDialog {
                    id: HOST_DIALOG_ID_BASE.saturating_add(alert.id.saturating_sub(1)),
                    source: HostDialogSource::Host,
                    task: "host".to_string(),
                    caption: alert.title.clone(),
                    text,
                    buttons: DialogButtons::Ok,
                    default_button: 1,
                    icon: match alert.severity {
                        AlertSeverity::Fatal | AlertSeverity::Error => DialogIcon::Error,
                        AlertSeverity::Warning => DialogIcon::Warning,
                        AlertSeverity::Info => DialogIcon::Information,
                    },
                    input: false,
                    input_limit: 0,
                    default_input: String::new(),
                }
            })
            .collect()
    }

    pub fn dismiss_dialog(&mut self, id: u64) -> bool {
        let Some(sequence) = id.checked_sub(HOST_DIALOG_ID_BASE) else {
            return false;
        };
        self.dismiss(sequence.saturating_add(1))
    }
}
