mod host_alert_queue;
pub use host_alert_queue::HostAlertQueue;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, OnceLock};

use crate::engine::Engine;
use crate::json::{self, Value};
use yu_vm::dialog::DialogRequest;

pub use yu_vm::dialog::{DialogButtons, DialogIcon};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostDialogSource {
    Script,
    Host,
}

impl HostDialogSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            HostDialogSource::Script => "script",
            HostDialogSource::Host => "host",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "script" => Some(HostDialogSource::Script),
            "host" => Some(HostDialogSource::Host),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostDialog {
    pub id: u64,

    pub source: HostDialogSource,

    pub task: String,

    pub caption: String,

    pub text: String,

    pub buttons: DialogButtons,

    pub default_button: u8,

    pub icon: DialogIcon,

    pub input: bool,

    pub input_limit: u32,

    pub default_input: String,
}

impl HostDialog {
    pub fn from_request(request: &DialogRequest) -> Self {
        Self {
            id: request.id,
            source: HostDialogSource::Script,
            task: request.task.clone(),
            caption: request.caption_display(),
            text: request.text_display(),
            buttons: request.buttons,
            default_button: request.default_button,
            icon: request.icon,
            input: request.input,
            input_limit: request.input_limit,
            default_input: request.default_input_display(),
        }
    }

    pub fn button_role(&self, index: u8) -> &'static str {
        self.buttons.label(index)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostDialogAnswer {
    pub id: u64,

    pub button: u8,

    pub input_text: Option<String>,
}

impl Engine {
    pub fn host_dialogs(&self) -> Vec<HostDialog> {
        self.pending_dialogs()
            .iter()
            .map(|request| {
                let mut dialog = HostDialog::from_request(request);
                if let Some(uif) = self.uif_profile() {
                    dialog.caption = uif.apply_ui(&dialog.caption);
                    dialog.text = uif.apply_ui(&dialog.text);
                    dialog.default_input = uif.apply_ui(&dialog.default_input);
                }
                dialog
            })
            .collect()
    }

    pub fn answer_host_dialog(&mut self, answer: &HostDialogAnswer) -> Result<(), yu_diag::Diag> {
        let codec = self
            .pending_dialogs()
            .iter()
            .find(|d| d.id == answer.id)
            .map_or(yu_format::Codec::Cp932, |d| d.codec);
        let text = match &answer.input_text {
            Some(input) => Some(DialogRequest::encode_input_with(codec, input)?),
            None => None,
        };
        self.answer_dialog(answer.id, answer.button, text.as_deref())
    }
}

pub fn dialogs_json(dialogs: &[HostDialog]) -> String {
    let mut entries = Vec::with_capacity(dialogs.len());
    for dialog in dialogs {
        let mut map = BTreeMap::new();
        map.insert("id".to_string(), Value::Number(dialog.id as f64));
        map.insert(
            "source".to_string(),
            Value::String(dialog.source.as_str().to_string()),
        );
        map.insert("task".to_string(), Value::String(dialog.task.clone()));
        map.insert("caption".to_string(), Value::String(dialog.caption.clone()));
        map.insert("text".to_string(), Value::String(dialog.text.clone()));
        let buttons = (1..=dialog.buttons.count())
            .map(|index| Value::String(dialog.button_role(index).to_string()))
            .collect();
        map.insert("buttons".to_string(), Value::Array(buttons));
        map.insert(
            "default_button".to_string(),
            Value::Number(f64::from(dialog.default_button)),
        );
        map.insert(
            "icon".to_string(),
            Value::String(dialog.icon.as_str().to_string()),
        );
        map.insert("input".to_string(), Value::Bool(dialog.input));
        map.insert(
            "input_limit".to_string(),
            Value::Number(f64::from(dialog.input_limit)),
        );
        map.insert(
            "default_input".to_string(),
            Value::String(dialog.default_input.clone()),
        );
        entries.push(Value::Object(map));
    }
    let mut root = BTreeMap::new();
    root.insert("protocol".to_string(), Value::Number(1.0));
    root.insert("dialogs".to_string(), Value::Array(entries));
    json::to_compact(&Value::Object(root))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum AlertSeverity {
    Info,
    Warning,
    Error,
    Fatal,
}

impl AlertSeverity {
    pub const fn as_str(self) -> &'static str {
        match self {
            AlertSeverity::Info => "info",
            AlertSeverity::Warning => "warning",
            AlertSeverity::Error => "error",
            AlertSeverity::Fatal => "fatal",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "info" => Some(AlertSeverity::Info),
            "warning" => Some(AlertSeverity::Warning),
            "error" => Some(AlertSeverity::Error),
            "fatal" => Some(AlertSeverity::Fatal),
            _ => None,
        }
    }

    pub const fn is_modal(self) -> bool {
        matches!(self, AlertSeverity::Error | AlertSeverity::Fatal)
    }

    pub const fn from_diag(severity: yu_diag::Severity) -> Option<Self> {
        match severity {
            yu_diag::Severity::Fatal => Some(AlertSeverity::Fatal),
            yu_diag::Severity::Recoverable
            | yu_diag::Severity::Unimplemented
            | yu_diag::Severity::Info
            | yu_diag::Severity::Verbose => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostAlert {
    pub id: u64,
    pub severity: AlertSeverity,

    pub title: String,

    pub text: String,

    pub code: String,

    pub source: String,

    pub location: String,

    pub detail: String,

    pub modal: bool,
}

impl HostAlert {
    fn new(
        severity: AlertSeverity,
        title: impl Into<String>,
        text: impl Into<String>,
        code: impl Into<String>,
        source: impl Into<String>,
    ) -> Self {
        Self {
            id: 0,
            severity,
            title: title.into(),
            text: text.into(),
            code: code.into(),
            source: source.into(),
            location: String::new(),
            detail: String::new(),
            modal: severity.is_modal(),
        }
    }
}

pub const MAX_ALERTS: usize = 32;

pub const HOST_DIALOG_ID_BASE: u64 = 1 << 40;

fn format_loc(loc: &yu_diag::Loc) -> String {
    match loc {
        yu_diag::Loc::Script {
            file,
            label,
            pc,
            cmd,
        } => {
            let mut out = match label {
                Some(label) => format!("{file}:{label}@{pc}"),
                None => format!("{file}@{pc}"),
            };
            if let Some(cmd) = cmd {
                out.push_str(&format!(" ({cmd})"));
            }
            out
        }
        yu_diag::Loc::Data { path, offset } => {
            format!("{}@{offset}", String::from_utf8_lossy(path))
        }
        yu_diag::Loc::Table { name } => format!("table:{name}"),
        yu_diag::Loc::None => String::new(),
    }
}

fn diag_detail(diag: &yu_diag::Diag) -> String {
    let mut out = format!(
        "code: {}\nseverity: {}\nboundary: {}",
        diag.code,
        diag.severity.as_str(),
        diag.boundary.as_str()
    );
    if !diag.detail.is_empty() {
        out.push_str("\ndetail: ");
        out.push_str(&diag.detail);
    }
    let location = format_loc(&diag.where_);
    if !location.is_empty() {
        out.push_str("\nlocation: ");
        out.push_str(&location);
    }
    for (index, cause) in diag.causes.iter().enumerate() {
        out.push_str(&format!(
            "\ncause[{}]: {} — {}",
            index + 1,
            cause.code,
            cause.detail
        ));
    }
    out
}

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
