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
    pub(super) fn new(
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

pub(super) fn format_loc(loc: &yu_diag::Loc) -> String {
    match loc {
        yu_diag::Loc::Script { file, label, pc, cmd } => {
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

pub(super) fn diag_detail(diag: &yu_diag::Diag) -> String {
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
        out.push_str(&format!("\ncause[{}]: {} — {}", index + 1, cause.code, cause.detail));
    }
    out
}
