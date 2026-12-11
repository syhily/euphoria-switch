use yu_log::{Boundary, Diag, Severity};

pub mod code {
   
    pub const COMMAND_UNIMPLEMENTED: &str = "sv.command.unimplemented";
   
    pub const COMMAND_UNKNOWN: &str = "sv.command.unknown";
   
    pub const ARG_TYPE: &str = "sv.arg.type";
   
    pub const ARG_MISSING: &str = "sv.arg.missing";
   
    pub const ARG_RANGE: &str = "sv.arg.range";
   
    pub const FILE_MISSING: &str = "sv.file.missing";
   
    pub const MEM_MISSING: &str = "sv.mem.missing";
   
    pub const FILE_READ: &str = "sv.file.read";
   
   
    pub const FILE_WRITE: &str = "sv.file.write";
   
    pub const FILE_DELETED: &str = "sv.file.deleted";
   
    pub const CONTAINER: &str = "sv.container";
   
    pub const IMAGE_SHAPE: &str = "sv.image.shape";

   
   
    pub const IMAGE_LAYOUT: &str = "sv.image.layout";
   
    pub const PATH_ESCAPE: &str = "sv.path.escape";
   
   
    pub const WRITE_REFUSED: &str = "sv.write.refused";
   
   
    pub const EXEC_REFUSED: &str = "sv.exec.refused";
   
    pub const INTERNAL: &str = "sv.internal";
   
    pub const LOG_TRUNCATED: &str = "sv.log.truncated";
}

pub const ALL_CODES: &[&str] = &[
    code::COMMAND_UNIMPLEMENTED,
    code::COMMAND_UNKNOWN,
    code::ARG_TYPE,
    code::ARG_MISSING,
    code::ARG_RANGE,
    code::FILE_MISSING,
    code::MEM_MISSING,
    code::FILE_READ,
    code::FILE_WRITE,
    code::FILE_DELETED,
    code::CONTAINER,
    code::IMAGE_SHAPE,
    code::IMAGE_LAYOUT,
    code::PATH_ESCAPE,
    code::WRITE_REFUSED,
    code::EXEC_REFUSED,
    code::INTERNAL,
    code::LOG_TRUNCATED,
];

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
    diag.where_ = yu_log::Loc::script(
        format!("sv@frame{frame}"),
        None,
        0,
        Some(command.to_string()),
    );
    diag
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn codes_are_unique_and_namespaced() {
        let mut seen = BTreeSet::new();
        for code in ALL_CODES {
            assert!(code.starts_with("sv."), "code outside sv.*: {code}");
            assert!(seen.insert(*code), "duplicate code: {code}");
        }
        assert_eq!(seen.len(), ALL_CODES.len());
    }
}
