pub mod code;

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_diag::Severity;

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
    diag.where_ = yu_diag::Loc::script(format!("snd@frame{frame}"), None, 0, Some(command.to_string()));
    diag
}
