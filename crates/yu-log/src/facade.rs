use std::sync::Arc;

use crate::console::JsonlFile;

pub type ConsoleFn = Arc<dyn Fn(FacadeLevel, &str, &str) + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FacadeLevel {
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

impl FacadeLevel {
    pub const fn as_str(self) -> &'static str {
        match self {
            FacadeLevel::Error => "error",
            FacadeLevel::Warn => "warn",
            FacadeLevel::Info => "info",
            FacadeLevel::Debug => "debug",
            FacadeLevel::Trace => "trace",
        }
    }

    fn from_log(level: log::Level) -> Self {
        match level {
            log::Level::Error => FacadeLevel::Error,
            log::Level::Warn => FacadeLevel::Warn,
            log::Level::Info => FacadeLevel::Info,
            log::Level::Debug => FacadeLevel::Debug,
            log::Level::Trace => FacadeLevel::Trace,
        }
    }

    fn to_log(self) -> log::Level {
        match self {
            FacadeLevel::Error => log::Level::Error,
            FacadeLevel::Warn => log::Level::Warn,
            FacadeLevel::Info => log::Level::Info,
            FacadeLevel::Debug => log::Level::Debug,
            FacadeLevel::Trace => log::Level::Trace,
        }
    }
}

#[must_use]
pub fn level_from_env(value: Option<&str>) -> FacadeLevel {
    value
        .and_then(|raw| crate::level::LogLevel::parse(raw).ok())
        .map_or(FacadeLevel::Warn, |level| level.facade_level())
}

pub fn json_line(
    level: &str,
    target: &str,
    file: Option<&str>,
    line: Option<u32>,
    message: &str,
) -> String {
    let mut out = String::with_capacity(128);
    out.push_str("{\"sub\":\"log\",\"level\":\"");
    out.push_str(level);
    out.push_str("\",\"target\":");
    crate::json::write_string(&mut out, target);
    out.push_str(",\"file\":");
    match file {
        Some(file) => crate::json::write_string(&mut out, file),
        None => out.push_str("null"),
    }
    out.push_str(",\"line\":");
    match line {
        Some(line) => out.push_str(&line.to_string()),
        None => out.push_str("null"),
    }
    out.push_str(",\"message\":");
    crate::json::write_string(&mut out, message);
    out.push('}');
    out
}

pub struct FacadeLogger {
    level: FacadeLevel,
    jsonl: Option<JsonlFile>,
    console: ConsoleFn,
}

impl FacadeLogger {
    #[must_use]
    pub fn new(level: FacadeLevel, jsonl: Option<JsonlFile>, console: ConsoleFn) -> Self {
        Self {
            level,
            jsonl,
            console,
        }
    }

    pub fn record_json_line(&self, record: &log::Record<'_>) -> String {
        let mut message = String::new();

        let _ = std::fmt::write(&mut message, *record.args());
        json_line(
            FacadeLevel::from_log(record.level()).as_str(),
            record.target(),
            record.file(),
            record.line(),
            &message,
        )
    }

    pub fn console_parts(&self, record: &log::Record<'_>) -> (FacadeLevel, String, String) {
        let mut message = String::new();
        let _ = std::fmt::write(&mut message, *record.args());
        (
            FacadeLevel::from_log(record.level()),
            record.target().to_string(),
            message,
        )
    }
}

impl log::Log for FacadeLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= self.level.to_log()
    }

    fn log(&self, record: &log::Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let (level, target, message) = self.console_parts(record);
        (self.console)(level, &target, &message);
        let line = json_line(
            level.as_str(),
            &target,
            record.file(),
            record.line(),
            &message,
        );
        if let Some(file) = &self.jsonl {
            file.write_raw(&line);
        }
    }

    fn flush(&self) {
        if let Some(file) = &self.jsonl {
            file.flush();
        }
    }
}

pub fn init(console: ConsoleFn) -> Option<FacadeLevel> {
    let jsonl = match std::env::var("YU_LOG_JSONL") {
        Ok(path) if !path.trim().is_empty() => match JsonlFile::create(path.trim()) {
            Ok(file) => Some(file),

            Err(error) => {
                (console)(
                    FacadeLevel::Warn,
                    "yu-log",
                    &format!(
                        "failed to open YU_LOG_JSONL `{}` ({error}); file logging disabled",
                        path.trim()
                    ),
                );
                None
            }
        },
        _ => None,
    };
    init_with(console, jsonl)
}

pub fn init_with(console: ConsoleFn, jsonl: Option<JsonlFile>) -> Option<FacadeLevel> {
    let level = level_from_env(std::env::var("YU_LOG").ok().as_deref());
    let logger = FacadeLogger::new(level, jsonl, console);
    log::set_max_level(level.to_log().to_level_filter());

    if log::set_boxed_logger(Box::new(logger)).is_err() {
        return None;
    }
    Some(level)
}
