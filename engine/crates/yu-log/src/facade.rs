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

pub(crate) fn json_line(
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

#[cfg(test)]
mod tests {
    use super::*;
    use log::Log as _;
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static CONSOLE_HITS: AtomicUsize = AtomicUsize::new(0);
    thread_local! {
        static LAST: RefCell<Option<(FacadeLevel, String, String)>> = const { RefCell::new(None) };
    }

    fn grab_console(level: FacadeLevel, target: &str, message: &str) {
        LAST.with(|slot| {
            *slot.borrow_mut() = Some((level, target.to_string(), message.to_string()));
        });
        CONSOLE_HITS.fetch_add(1, Ordering::SeqCst);
    }

    macro_rules! test_record {
        ($level:expr, $target:expr, $message:expr) => {
            log::Record::builder()
                .level($level)
                .target($target)
                .file(Some("src/lib.rs"))
                .line(Some(42))
                .args(format_args!($message))
                .build()
        };
    }

    #[test]
    fn env_level_parses_with_warn_default() {
        assert_eq!(level_from_env(None), FacadeLevel::Warn);
        assert_eq!(level_from_env(Some("trace")), FacadeLevel::Trace);
        assert_eq!(level_from_env(Some("WARN")), FacadeLevel::Warn);
        assert_eq!(level_from_env(Some("quiet")), FacadeLevel::Warn);
        assert_eq!(level_from_env(Some("nonsense")), FacadeLevel::Warn);

        assert_eq!(level_from_env(Some("verbose")), FacadeLevel::Trace);
    }

    #[test]
    fn record_line_has_stable_shape_and_escaping() {
        let logger = FacadeLogger::new(FacadeLevel::Trace, None, Arc::new(grab_console));
        let line = logger.record_json_line(&test_record!(
            log::Level::Warn,
            "wgpu::backend",
            "quote \" and \\ slash"
        ));
        assert_eq!(
            line,
            "{\"sub\":\"log\",\"level\":\"warn\",\"target\":\"wgpu::backend\",\
             \"file\":\"src/lib.rs\",\"line\":42,\
             \"message\":\"quote \\\" and \\\\ slash\"}"
        );
        let parsed = crate::json::parse(&line).expect("jsonl parses");
        let obj = crate::json::as_obj(&parsed).expect("object");
        assert_eq!(
            crate::json::as_str(crate::json::get(obj, "sub").expect("sub")).expect("str"),
            "log"
        );
    }

    #[test]
    fn level_filter_gates_console_and_jsonl() {
        let _ = CONSOLE_HITS.load(Ordering::SeqCst);
        let logger = FacadeLogger::new(FacadeLevel::Warn, None, Arc::new(grab_console));
        logger.log(&test_record!(log::Level::Info, "wgpu", "filtered out"));
        assert_eq!(CONSOLE_HITS.load(Ordering::SeqCst), 0, "info filtered");
        logger.log(&test_record!(log::Level::Error, "wgpu", "kept"));
        assert_eq!(CONSOLE_HITS.load(Ordering::SeqCst), 1, "error kept");
        assert!(logger.enabled(&log::Metadata::builder().level(log::Level::Warn).build()));
        assert!(!logger.enabled(&log::Metadata::builder().level(log::Level::Debug).build()));
    }

    #[test]
    fn console_parts_carry_level_target_message() {
        let logger = FacadeLogger::new(FacadeLevel::Warn, None, Arc::new(grab_console));
        let (level, target, message) =
            logger.console_parts(&test_record!(log::Level::Error, "naga", "bad shader"));
        assert_eq!(
            (level.as_str(), target.as_str(), message.as_str()),
            ("error", "naga", "bad shader")
        );
    }

    #[test]
    fn json_line_escapes_and_orders_fields() {
        let line = json_line("warn", "t", None, None, "a\"b");
        assert_eq!(
            line,
            "{\"sub\":\"log\",\"level\":\"warn\",\"target\":\"t\",\"file\":null,\"line\":null,\"message\":\"a\\\"b\"}"
        );
    }
}
