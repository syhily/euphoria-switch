#![forbid(unsafe_code)]

pub mod capture;
pub mod engine;
pub mod graphics_profile;
pub mod host_clock;
pub mod host_paths;
pub mod host_ui;
pub mod identity;
pub mod keys;
pub mod math3d_scale;
pub mod movie;
pub mod patch;
pub mod project;
pub mod subtitles;
pub mod translation;
pub mod uif;

pub use yu_format::key::SCRIPT_KEY;
pub use yu_gfx::CompositorFrame;
pub use yu_gfx::LayerId;
pub use yu_gfx::LayerStatus;
pub use yu_gfx::RectI;
pub use yu_gfx::SizeU32;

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

    pub fn from_diag(diag: yu_diag::Diag) -> Self {
        Self {
            exit: EXIT_FAIL,
            message: diag.to_string(),
            diag: Some(Box::new(diag)),
        }
    }

    pub fn runtime(message: impl Into<String>) -> Self {
        Self::new(EXIT_FAIL, message)
    }

    pub fn missing(message: impl Into<String>) -> Self {
        Self::new(EXIT_MISSING, message)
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
        Self::from_diag(value)
    }
}

impl From<&str> for Failure {
    fn from(value: &str) -> Self {
        Self::runtime(value)
    }
}

pub type CliResult<T> = Result<T, Failure>;
