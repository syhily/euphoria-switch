use yu_log::{Boundary, Diag, Severity};

pub mod code {
   
   
    pub const COMMAND_UNIMPLEMENTED: &str = "snd.command.unimplemented";
   
    pub const COMMAND_UNKNOWN: &str = "snd.command.unknown";
   
    pub const ARG_TYPE: &str = "snd.arg.type";
   
    pub const ARG_RANGE: &str = "snd.arg.range";
   
    pub const ARG_MISSING: &str = "snd.arg.missing";
   
    pub const LAYER_MISSING: &str = "snd.layer.missing";
   
    pub const LAYER_INVALID_ID: &str = "snd.layer.invalid_id";
   
    pub const FILE_MISSING: &str = "snd.file.missing";
   
    pub const FILE_READ: &str = "snd.file.read";
   
    pub const DECODE_FAILED: &str = "snd.decode.failed";
   
    pub const STREAM_UNDERRUN: &str = "snd.stream.underrun";
   
    pub const CODEC_UNSUPPORTED: &str = "snd.codec.unsupported";
   
    pub const QUERY_UNSUPPORTED: &str = "snd.query.unsupported";
   
   
    pub const QUERY_MULTI: &str = "snd.query.multi";
   
    pub const DEVICE_ABSENT: &str = "snd.device.absent";
   
    pub const INTERNAL: &str = "snd.internal";
   
    pub const LOG_TRUNCATED: &str = "snd.log.truncated";
}

pub const ALL_CODES: &[&str] = &[
    code::COMMAND_UNIMPLEMENTED,
    code::COMMAND_UNKNOWN,
    code::ARG_TYPE,
    code::ARG_RANGE,
    code::ARG_MISSING,
    code::LAYER_MISSING,
    code::LAYER_INVALID_ID,
    code::FILE_MISSING,
    code::FILE_READ,
    code::DECODE_FAILED,
    code::STREAM_UNDERRUN,
    code::CODEC_UNSUPPORTED,
    code::QUERY_UNSUPPORTED,
    code::QUERY_MULTI,
    code::DEVICE_ABSENT,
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
        format!("snd@frame{frame}"),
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
            assert!(code.starts_with("snd."), "code outside snd.*: {code}");
            assert!(seen.insert(*code), "duplicate code: {code}");
        }
        assert_eq!(seen.len(), ALL_CODES.len());
    }
}
