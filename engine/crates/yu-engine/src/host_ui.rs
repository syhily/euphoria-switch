use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, OnceLock};

use crate::engine::Engine;
use crate::json::{self, Value};
use yu_rt::dialog::DialogRequest;

pub use yu_rt::dialog::{DialogButtons, DialogIcon};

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

    pub fn answer_host_dialog(&mut self, answer: &HostDialogAnswer) -> Result<(), yu_log::Diag> {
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

    pub const fn from_diag(severity: yu_log::Severity) -> Option<Self> {
        match severity {
            yu_log::Severity::Fatal => Some(AlertSeverity::Fatal),
            yu_log::Severity::Recoverable
            | yu_log::Severity::Unimplemented
            | yu_log::Severity::Info
            | yu_log::Severity::Verbose => None,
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

#[derive(Debug)]
pub struct HostAlertQueue {
    next_id: u64,
    alerts: Vec<HostAlert>,

    seen: BTreeSet<(String, String, String)>,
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

    fn push(&mut self, mut alert: HostAlert) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        alert.id = id;
        self.alerts.push(alert);
        id
    }

    pub fn ingest_diag(&mut self, diag: &yu_log::Diag) -> u64 {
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
        let mut alert = HostAlert::new(
            severity,
            "YU-RIS Debug Info",
            text,
            diag.code.to_string(),
            "engine",
        );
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

fn format_loc(loc: &yu_log::Loc) -> String {
    match loc {
        yu_log::Loc::Script {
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
        yu_log::Loc::Data { path, offset } => {
            format!("{}@{offset}", String::from_utf8_lossy(path))
        }
        yu_log::Loc::Table { name } => format!("table:{name}"),
        yu_log::Loc::None => String::new(),
    }
}

fn diag_detail(diag: &yu_log::Diag) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn cp932(text: &str) -> Vec<u8> {
        yu_format::Codec::Cp932
            .encode(text, &[])
            .expect("the test text must be encodable")
    }

    fn input_request() -> DialogRequest {
        DialogRequest {
            id: 7,
            task: "es_Scenario".to_string(),
            caption: cp932("名前"),
            text: cp932("名前を入力してください"),
            buttons: DialogButtons::Ok,
            default_button: 1,
            icon: DialogIcon::None,
            input: true,
            input_limit: 0,
            default_input: cp932("彼女のクラブはあのクラブ"),
            let_target: None,
            letstr_target: None,
            ignored_params: Vec::new(),
            codec: yu_format::Codec::Cp932,
        }
    }

    fn yes_no_request() -> DialogRequest {
        DialogRequest {
            id: 8,
            task: "es.IDSubTask".to_string(),
            caption: cp932("確認"),
            text: cp932("終了しますか?"),
            buttons: DialogButtons::YesNo,
            default_button: 1,
            icon: DialogIcon::Question,
            input: false,
            input_limit: 0,
            default_input: Vec::new(),
            let_target: None,
            letstr_target: None,
            ignored_params: Vec::new(),
            codec: yu_format::Codec::Cp932,
        }
    }

    #[test]
    fn host_dialog_maps_display_text_and_semantics() {
        let dialog = HostDialog::from_request(&input_request());
        assert_eq!(dialog.id, 7);
        assert_eq!(dialog.task, "es_Scenario");
        assert_eq!(dialog.caption, "名前");
        assert_eq!(dialog.text, "名前を入力してください");
        assert_eq!(dialog.default_input, "彼女のクラブはあのクラブ");
        assert!(dialog.input);
        assert_eq!(dialog.buttons, DialogButtons::Ok);
        assert_eq!(dialog.button_role(1), "ok");
        assert_eq!(
            dialog.button_role(2),
            "",
            "an OK-style dialog has no second button"
        );
    }

    #[test]
    fn host_dialogs_json_has_stable_contract() {
        let dialogs = vec![
            HostDialog::from_request(&input_request()),
            HostDialog::from_request(&yes_no_request()),
        ];
        let text = dialogs_json(&dialogs);
        let value = json::parse(&text).expect("must be valid JSON");
        assert_eq!(value.get("protocol").and_then(Value::as_u64), Some(1));
        let list = value
            .get("dialogs")
            .and_then(Value::as_array)
            .expect("the dialogs array");
        assert_eq!(list.len(), 2);

        let input = &list[0];
        assert_eq!(input.get("id").and_then(Value::as_u64), Some(7));
        assert_eq!(
            input.get("source").and_then(Value::as_str),
            Some("script"),
            "a script DIALOG must be marked source=script"
        );
        assert_eq!(input.get("caption").and_then(Value::as_str), Some("名前"));
        assert_eq!(input.get("input").and_then(Value::as_bool), Some(true));
        assert_eq!(
            input.get("default_input").and_then(Value::as_str),
            Some("彼女のクラブはあのクラブ")
        );
        let buttons = input
            .get("buttons")
            .and_then(Value::as_array)
            .expect("the buttons array");
        assert_eq!(buttons.len(), 1);
        assert_eq!(buttons[0].as_str(), Some("ok"));

        let yes_no = &list[1];
        assert_eq!(yes_no.get("icon").and_then(Value::as_str), Some("question"));
        let buttons = yes_no
            .get("buttons")
            .and_then(Value::as_array)
            .expect("the buttons array");
        let roles: Vec<&str> = buttons.iter().filter_map(Value::as_str).collect();
        assert_eq!(
            roles,
            vec!["yes", "no"],
            "button roles follow 1-based order"
        );
        assert_eq!(yes_no.get("input").and_then(Value::as_bool), Some(false));
    }

    fn fatal_diag() -> yu_log::Diag {
        yu_log::Diag::fatal("rt.expr.div_zero", yu_log::Boundary::Script)
            .with_detail("integer division by 0")
            .at(yu_log::Loc::script(
                "es_Scenario",
                Some("SHOW".to_string()),
                321,
                Some("LET".to_string()),
            ))
    }

    #[test]
    fn alert_severity_maps_only_user_visible_diags() {
        assert_eq!(
            AlertSeverity::from_diag(yu_log::Severity::Fatal),
            Some(AlertSeverity::Fatal)
        );
        assert_eq!(
            AlertSeverity::from_diag(yu_log::Severity::Recoverable),
            None,
            "warnings go to the log/diagnostic panel only, never to the user"
        );
        assert_eq!(
            AlertSeverity::from_diag(yu_log::Severity::Unimplemented),
            None,
            "not-implemented notices go to the diagnostic panel only"
        );
        assert_eq!(AlertSeverity::from_diag(yu_log::Severity::Info), None);
        assert!(AlertSeverity::Fatal.is_modal());
        assert!(!AlertSeverity::Warning.is_modal());
    }

    #[test]
    fn diag_alert_dedupes_and_dismiss_removes() {
        let mut queue = HostAlertQueue::new();
        let diag = fatal_diag();
        let id = queue.ingest_diag(&diag);
        assert!(id > 0);
        assert_eq!(queue.len(), 1);
        assert_eq!(
            queue.ingest_diag(&diag),
            0,
            "the same diagnostic must not pop twice"
        );
        assert_eq!(queue.alerts()[0].severity, AlertSeverity::Fatal);
        assert_eq!(queue.alerts()[0].source, "engine");
        assert_eq!(queue.alerts()[0].location, "es_Scenario:SHOW@321 (LET)");
        assert!(queue.alerts()[0].detail.contains("code: rt.expr.div_zero"));
        assert!(!queue.alerts()[0].detail.contains("cause["));

        assert!(queue.dismiss(id));
        assert!(queue.is_empty());
        assert!(
            !queue.dismiss(id),
            "a repeated dismiss must fail explicitly"
        );
    }

    #[test]
    fn unimplemented_diag_stays_out_of_alert_queue() {
        let mut queue = HostAlertQueue::new();
        let diag = yu_log::Diag::unimplemented("rt.cmd.unimplemented", yu_log::Boundary::Script)
            .with_detail("CMD 9999");
        assert_eq!(queue.ingest_diag(&diag), 0);
        assert!(queue.is_empty());
    }

    #[test]
    fn panic_and_boot_alerts_are_always_new() {
        let mut queue = HostAlertQueue::new();
        let first = queue.push_panic("boom", "src/lib.rs:1:1", "backtrace");
        let second = queue.push_panic("boom", "src/lib.rs:1:1", "backtrace");
        assert_ne!(
            first, second,
            "two panics must each be individually acknowledged"
        );
        assert_eq!(queue.alerts().len(), 2);
        let boot = queue.push_boot_error("data.ypf does not exist");
        assert_eq!(queue.alerts()[2].severity, AlertSeverity::Error);
        assert_eq!(queue.alerts()[2].source, "boot");
        assert!(queue.dismiss(boot));
    }

    #[test]
    fn script_errors_dedupe_by_text() {
        let mut queue = HostAlertQueue::new();
        assert!(queue.ingest_script_error("text internal error") > 0);
        assert_eq!(queue.ingest_script_error("text internal error"), 0);
        assert_eq!(queue.alerts()[0].severity, AlertSeverity::Error);
        assert_eq!(queue.alerts()[0].code, "script.error");
    }

    #[test]
    fn host_alerts_are_presented_as_dialogs() {
        let mut queue = HostAlertQueue::new();
        let id = queue.push_panic("a\"b\\c\n", "es@1", "line1\nline2");
        assert!(id > 0);
        let dialogs = queue.dialogs();
        assert_eq!(dialogs.len(), 1);
        let dialog = &dialogs[0];
        assert_eq!(dialog.source, HostDialogSource::Host);
        assert_eq!(dialog.id, HOST_DIALOG_ID_BASE);
        assert_eq!(dialog.caption, "Kernel panic");
        assert_eq!(dialog.buttons, DialogButtons::Ok);
        assert_eq!(dialog.icon, DialogIcon::Error);
        assert!(!dialog.input);
        assert!(
            dialog.text.contains("line1\nline2"),
            "diagnostic details must be merged into the body: {}",
            dialog.text
        );

        let text = dialogs_json(&dialogs);
        let value = json::parse(&text).expect("must be valid JSON");
        let list = value
            .get("dialogs")
            .and_then(Value::as_array)
            .expect("the dialogs array");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].get("source").and_then(Value::as_str), Some("host"));
        assert_eq!(
            list[0].get("id").and_then(Value::as_u64),
            Some(HOST_DIALOG_ID_BASE)
        );
        assert_eq!(
            list[0].get("text").and_then(Value::as_str),
            Some(dialog.text.as_str()),
            "escaping must round-trip"
        );
        assert_eq!(
            list[0].get("caption").and_then(Value::as_str),
            Some("Kernel panic")
        );

        assert!(
            !queue.dismiss_dialog(7),
            "VM IDs cannot be consumed by host messages"
        );
        assert!(queue.dismiss_dialog(HOST_DIALOG_ID_BASE));
        assert!(queue.dialogs().is_empty());
    }

    #[test]
    fn recoverable_diags_stay_out_of_user_visible_alerts() {
        let mut queue = HostAlertQueue::new();
        for index in 0..(MAX_ALERTS + 4) {
            let diag = yu_log::Diag::recoverable("gfx.texture.missing", yu_log::Boundary::Domain)
                .with_detail(format!("layer {index}"));
            assert_eq!(
                queue.ingest_diag(&diag),
                0,
                "warnings must not enter the modal queue"
            );
        }
        assert!(queue.is_empty(), "warnings produce no user-visible prompt");
        assert!(
            queue.dialogs().is_empty(),
            "warnings must not appear in the DIALOG snapshot"
        );
    }

    #[test]
    fn dialogs_json_escapes_and_handles_empty() {
        assert_eq!(dialogs_json(&[]), r#"{"dialogs":[],"protocol":1}"#);

        let mut request = yes_no_request();
        request.text = cp932("a\"b\\c\n");
        let text = dialogs_json(&[HostDialog::from_request(&request)]);
        assert!(
            text.contains(r#""text":"a\"b\\c\n""#),
            "quotes/backslashes/newlines must be escaped: {text}"
        );
        let value = json::parse(&text).expect("still valid JSON after escaping");
        assert_eq!(
            value
                .get("dialogs")
                .and_then(Value::as_array)
                .and_then(|list| list.first())
                .and_then(|dialog| dialog.get("text"))
                .and_then(Value::as_str),
            Some("a\"b\\c\n"),
            "escaping must round-trip"
        );
    }

    #[test]
    fn boot_progress_json_has_stable_contract() {
        report_boot_progress("mount", "mounting game data…");
        let value = json::parse(&boot_progress_json()).expect("valid JSON");
        assert_eq!(value.get("active").and_then(Value::as_bool), Some(true));
        assert_eq!(value.get("stage").and_then(Value::as_str), Some("mount"));
        assert_eq!(
            value.get("detail").and_then(Value::as_str),
            Some("mounting game data…")
        );

        finish_boot_progress();
        let value = json::parse(&boot_progress_json()).expect("valid JSON");
        assert_eq!(value.get("active").and_then(Value::as_bool), Some(false));
        assert_eq!(value.get("stage").and_then(Value::as_str), Some("ready"));
    }
}
