use log::Log as _;
use std::cell::RefCell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use yu_log::facade::*;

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
    let parsed = yu_log::json::parse(&line).expect("jsonl parses");
    let obj = yu_log::json::as_obj(&parsed).expect("object");
    assert_eq!(
        yu_log::json::as_str(yu_log::json::get(obj, "sub").expect("sub")).expect("str"),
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
