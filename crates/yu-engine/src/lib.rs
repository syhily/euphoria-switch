#![forbid(unsafe_code)]

pub mod capture;
pub mod engine;
pub mod host_paths;
pub mod identity;
pub mod movie;
pub mod project;
pub mod subtitles;

pub use engine::clock::local_now;
pub use yu_format::key::SCRIPT_KEY;

pub const ENTRY_LABEL: &str = "SYSTEM_START";
pub const EXIT_FAIL: i32 = 2;
pub const EXIT_MISSING: i32 = 3;
#[derive(Clone, Debug)]
pub struct Failure {
    pub exit: i32,
    pub message: String,
    pub diag: Option<Box<yu_diag::Diag>>,
}
impl Failure {
    pub fn new(exit: i32, message: impl Into<String>) -> Self {
        Self {
            exit,
            message: message.into(),
            diag: None,
        }
    }

    pub fn runtime(message: impl Into<String>) -> Self {
        Self::new(EXIT_FAIL, message)
    }

    pub fn usage(message: impl Into<String>) -> Self {
        Self::new(EXIT_FAIL, message)
    }
}
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for Failure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.diag.as_deref().map(|d| d as &(dyn std::error::Error + 'static))
    }
}
impl From<String> for Failure {
    fn from(value: String) -> Self {
        Self::runtime(value)
    }
}
impl From<yu_diag::Diag> for Failure {
    fn from(value: yu_diag::Diag) -> Self {
        Self {
            exit: EXIT_FAIL,
            message: value.to_string(),
            diag: Some(Box::new(value)),
        }
    }
}
impl From<&str> for Failure {
    fn from(value: &str) -> Self {
        Self::runtime(value)
    }
}
pub type CliResult<T> = Result<T, Failure>;
