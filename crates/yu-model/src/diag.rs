use yu_diag::Boundary;
use yu_diag::Diag;
use yu_diag::Loc;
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

pub fn at_script(mut diag: Diag, file: impl Into<String>, pc: u32, cmd: Option<String>) -> Diag {
    diag.where_ = Loc::script(file, None, pc, cmd);
    diag
}

pub fn at_script_task(
    mut diag: Diag,
    file: impl Into<String>,
    task: Option<String>,
    pc: u32,
    cmd: Option<String>,
) -> Diag {
    diag.where_ = Loc::script(file, task, pc, cmd);
    diag
}

pub fn at_table(mut diag: Diag, name: impl Into<String>) -> Diag {
    diag.where_ = Loc::table(name);
    diag
}

pub fn at_data(mut diag: Diag, path: &[u8], offset: u64) -> Diag {
    diag.where_ = Loc::data(path.to_vec(), offset);
    diag
}

pub fn cmd_unimplemented(name: &str, detail: impl Into<String>) -> Diag {
    unimplemented(
        code::rt::CMD_UNIMPLEMENTED,
        Boundary::Script,
        format!("{name}: {}", detail.into()),
    )
}

pub fn undetermined(detail: impl Into<String>) -> Diag {
    unimplemented(code::rt::UNDETERMINED, Boundary::Script, detail)
}
