use crate::console::MinLevel;
use crate::facade::FacadeLevel;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Quiet,
    Error,
    Warn,

    Info,
    Debug,
    Trace,

    Verbose,
}

impl LogLevel {
    pub const ALL: [LogLevel; 7] = [
        LogLevel::Quiet,
        LogLevel::Error,
        LogLevel::Warn,
        LogLevel::Info,
        LogLevel::Debug,
        LogLevel::Trace,
        LogLevel::Verbose,
    ];

    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "" => Ok(LogLevel::Info),
            "quiet" => Ok(LogLevel::Quiet),
            "error" => Ok(LogLevel::Error),
            "warn" => Ok(LogLevel::Warn),
            "info" => Ok(LogLevel::Info),
            "debug" => Ok(LogLevel::Debug),
            "trace" => Ok(LogLevel::Trace),
            "verbose" => Ok(LogLevel::Verbose),
            other => Err(format!(
                "log_level accepts only {}, got `{other}`",
                Self::ALL
                    .iter()
                    .map(|level| level.as_str())
                    .collect::<Vec<_>>()
                    .join("|")
            )),
        }
    }

    #[must_use]
    pub fn from_value_or_default(value: Option<&str>) -> Self {
        value
            .and_then(|raw| Self::parse(raw).ok())
            .unwrap_or(Self::Info)
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            LogLevel::Quiet => "quiet",
            LogLevel::Error => "error",
            LogLevel::Warn => "warn",
            LogLevel::Info => "info",
            LogLevel::Debug => "debug",
            LogLevel::Trace => "trace",
            LogLevel::Verbose => "verbose",
        }
    }

    #[must_use]
    pub const fn min_level(self) -> MinLevel {
        match self {
            LogLevel::Quiet | LogLevel::Error | LogLevel::Warn => MinLevel::Quiet,
            LogLevel::Info | LogLevel::Debug | LogLevel::Trace => MinLevel::Normal,
            LogLevel::Verbose => MinLevel::Verbose,
        }
    }

    #[must_use]
    pub const fn facade_level(self) -> FacadeLevel {
        match self {
            LogLevel::Quiet | LogLevel::Warn => FacadeLevel::Warn,
            LogLevel::Error => FacadeLevel::Error,
            LogLevel::Info => FacadeLevel::Info,
            LogLevel::Debug => FacadeLevel::Debug,
            LogLevel::Trace | LogLevel::Verbose => FacadeLevel::Trace,
        }
    }
}
