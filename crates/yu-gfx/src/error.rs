pub mod code;

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_diag::Loc;
use yu_diag::Severity;

pub fn fatal(code: &'static str, detail: impl Into<String>) -> Diag {
    Diag::new(code, Severity::Fatal, Boundary::Domain).with_detail(detail)
}

pub fn recoverable(code: &'static str, detail: impl Into<String>) -> Diag {
    Diag::new(code, Severity::Recoverable, Boundary::Domain).with_detail(detail)
}

pub fn unimplemented(code: &'static str, detail: impl Into<String>) -> Diag {
    Diag::new(code, Severity::Unimplemented, Boundary::Domain).with_detail(detail)
}

pub fn info(code: &'static str, detail: impl Into<String>) -> Diag {
    Diag::new(code, Severity::Info, Boundary::Domain).with_detail(detail)
}

pub fn verbose(code: &'static str, detail: impl Into<String>) -> Diag {
    Diag::new(code, Severity::Verbose, Boundary::Domain).with_detail(detail)
}

pub fn at_command(mut diag: Diag, frame: u64, command: &str) -> Diag {
    diag.where_ = Loc::script(format!("gfx@frame{frame}"), None, 0, Some(command.to_string()));
    diag
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DiagAt {
    pub script: String,
    pub pc: u32,
    pub cmd: Option<String>,
}

impl DiagAt {
    pub fn display(&self) -> String {
        format!("{} pc{}", self.script, self.pc)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameDiag {
    pub code: String,
    pub severity: &'static str,
    pub command: String,
    pub detail: String,
    pub count: u32,
    pub at: Vec<DiagAt>,
    pub at_more: u64,
}

pub const MAX_FRAME_AT: usize = 8;

impl FrameDiag {
    pub fn new(code: impl Into<String>, severity: Severity, command: &str, detail: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            severity: severity.as_str(),
            command: command.to_string(),
            detail: detail.into(),
            count: 1,
            at: Vec::new(),
            at_more: 0,
        }
    }

    pub fn push_at(&mut self, at: &DiagAt) {
        if self.at.contains(at) {
            return;
        }
        if self.at.len() < MAX_FRAME_AT {
            self.at.push(at.clone());
        } else {
            self.at_more += 1;
        }
    }
}
