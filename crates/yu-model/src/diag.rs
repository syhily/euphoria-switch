use yu_diag::Boundary;
use yu_diag::Diag;
use yu_diag::Severity;

use crate::code;

pub fn fatal(code: &'static str, boundary: Boundary, detail: impl Into<String>) -> Diag {
    Diag::new(code, Severity::Fatal, boundary).with_detail(detail)
}

pub fn recoverable(code: &'static str, boundary: Boundary, detail: impl Into<String>) -> Diag {
    Diag::new(code, Severity::Recoverable, boundary).with_detail(detail)
}

pub fn unimplemented(code: &'static str, boundary: Boundary, detail: impl Into<String>) -> Diag {
    Diag::new(code, Severity::Unimplemented, boundary).with_detail(detail)
}

pub fn info(code: &'static str, boundary: Boundary, detail: impl Into<String>) -> Diag {
    Diag::new(code, Severity::Info, boundary).with_detail(detail)
}

pub fn verbose(code: &'static str, boundary: Boundary, detail: impl Into<String>) -> Diag {
    Diag::new(code, Severity::Verbose, boundary).with_detail(detail)
}

pub fn cmd_unimplemented(name: &str, detail: impl Into<String>) -> Diag {
    unimplemented(
        code::rt::CMD_UNIMPLEMENTED,
        Boundary::Script,
        format!("{name}: {}", detail.into()),
    )
}
