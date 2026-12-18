mod jsonl_file;
pub use jsonl_file::JsonlFile;
mod console_group;
pub use console_group::Console;

use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{self, IsTerminal, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use crate::facade::FacadeLevel;
use crate::{Diag, Loc, Severity};

pub const CHANNELS: &[(&str, &str)] = &[
    ("vfs.", "vfs"),
    ("fmt.", "fmt"),
    ("table.", "table"),
    ("rt.", "vm"),
    ("gfx.", "gfx"),
    ("snd.", "sound"),
    ("sv.", "save"),
    ("inp.", "inp"),
    ("platform.", "platform"),
    ("log.", "log"),
    ("host.", "host"),
];

pub const CHANNEL_FALLBACK: &str = "core";

pub fn channel_for_code(code: &str) -> &'static str {
    for (prefix, channel) in CHANNELS {
        if code.starts_with(prefix) {
            return channel;
        }
    }
    CHANNEL_FALLBACK
}

pub fn severity_word(severity: Severity) -> &'static str {
    match severity {
        Severity::Fatal => "FATAL",
        Severity::Recoverable => "WARN",
        Severity::Unimplemented => "UNIMP",
        Severity::Info => "INFO",
        Severity::Verbose => "VERB",
    }
}

pub fn severity_color(severity: Severity) -> &'static str {
    match severity {
        Severity::Fatal => "1;37;41",
        Severity::Recoverable | Severity::Unimplemented => "33",
        Severity::Info => "32",

        Severity::Verbose => "90",
    }
}

pub fn facade_word(level: FacadeLevel) -> &'static str {
    match level {
        FacadeLevel::Error => "ERROR",
        FacadeLevel::Warn => "WARN",
        FacadeLevel::Info => "INFO",
        FacadeLevel::Debug => "DEBUG",
        FacadeLevel::Trace => "TRACE",
    }
}

pub fn facade_color(level: FacadeLevel) -> &'static str {
    match level {
        FacadeLevel::Error => "1;31",
        FacadeLevel::Warn => "33",
        FacadeLevel::Info => "32",
        FacadeLevel::Debug => "36",
        FacadeLevel::Trace => "90",
    }
}

pub fn host_word(level: HostLevel) -> &'static str {
    match level {
        HostLevel::Error => "ERROR",
        HostLevel::Warn => "WARN",
        HostLevel::Info => "INFO",
        HostLevel::Verbose => "VERB",
    }
}

pub fn host_color(level: HostLevel) -> &'static str {
    match level {
        HostLevel::Error => "1;31",
        HostLevel::Warn => "33",
        HostLevel::Info => "32",
        HostLevel::Verbose => "90",
    }
}

fn host_level_json(level: HostLevel) -> &'static str {
    match level {
        HostLevel::Error => "error",
        HostLevel::Warn => "warn",
        HostLevel::Info => "info",
        HostLevel::Verbose => "verbose",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostLevel {
    Info,
    Warn,
    Error,
    Verbose,
}

impl HostLevel {
    fn passes(self, min: MinLevel) -> bool {
        match self {
            HostLevel::Verbose => min == MinLevel::Verbose,
            _ => true,
        }
    }
}

static COLOR_OVERRIDE: OnceLock<bool> = OnceLock::new();
static COLOR_STATE: OnceLock<(bool, Option<&'static str>)> = OnceLock::new();

pub fn set_color_override(on: bool) {
    let _ = COLOR_OVERRIDE.set(on);
}

pub fn resolve_color() -> bool {
    color_state().0
}

pub fn color_auto_off_reason() -> Option<&'static str> {
    color_state().1
}

fn color_state() -> &'static (bool, Option<&'static str>) {
    COLOR_STATE.get_or_init(|| {
        if let Some(on) = COLOR_OVERRIDE.get() {
            return (*on, None);
        }
        if clicolor_force() {
            return (true, None);
        }
        if no_color_set() {
            return (false, Some("NO_COLOR"));
        }
        if std::io::stderr().is_terminal() {
            (true, None)
        } else {
            (
                false,
                Some("stderr is not a terminal (force with --color on)"),
            )
        }
    })
}

fn no_color_set() -> bool {
    std::env::var_os("NO_COLOR")
        .map(|v| !v.is_empty())
        .unwrap_or(false)
}

fn clicolor_force() -> bool {
    std::env::var("CLICOLOR_FORCE")
        .map(|v| v == "1")
        .unwrap_or(false)
}

static STARTED: OnceLock<Instant> = OnceLock::new();

pub fn init_process_start() {
    let _ = STARTED.set(Instant::now());
}

fn elapsed_secs() -> f64 {
    STARTED
        .get()
        .map(|t| t.elapsed().as_secs_f64())
        .unwrap_or(0.0)
}

pub const TIME_COLOR: &str = "90";

pub fn channel_color(channel: &str) -> &'static str {
    match channel {
        "vm" => "36",

        "gfx" => "35",

        "sound" => "34",

        "save" => "96",

        "vfs" => "94",

        "fmt" => "95",

        "table" => "93",

        "inp" => "92",

        "platform" => "37",

        "log" | "log-facade" => "90",

        "host" => "93",

        _ => "97",
    }
}

pub fn format_line(
    secs: f64,
    word: &str,
    color_code: &str,
    channel: &str,
    body: &str,
    color: bool,
) -> String {
    let mut out = String::with_capacity(body.len() + 72);
    if color {
        out.push_str("\x1b[90m");
        out.push_str(&format!("[{secs:>+9.3}s]"));
        out.push_str("\x1b[0m ");

        out.push_str(&format!("\x1b[1;{color_code}m{word:<5}\x1b[0m "));

        out.push_str(&format!(
            "\x1b[{}m[{channel}]\x1b[0m ",
            channel_color(channel)
        ));
    } else {
        out.push_str(&format!("[{secs:>+9.3}s] {word:<5} [{channel}] "));
    }
    if !color {
        out.push_str(body);
        return out;
    }
    let mut first = true;
    for line in body.split('\n') {
        if !first {
            out.push('\n');
        }
        first = false;
        if line.is_empty() {
            continue;
        }
        out.push_str("\x1b[");
        out.push_str(color_code);
        out.push('m');
        out.push_str(line);
        out.push_str("\x1b[0m");
    }
    out
}

pub fn loc_display(loc: &Loc) -> Option<String> {
    match loc {
        Loc::Script { file, pc, .. } => Some(format!("{file} pc{pc}")),
        Loc::Data { path, offset } => {
            Some(format!("{}+0x{offset:x}", String::from_utf8_lossy(path)))
        }
        Loc::Table { name } => Some(format!("table {name}")),
        Loc::None => None,
    }
}

pub fn at_list_display(at: &[String], more: u64) -> String {
    let mut parts: Vec<String> = at.iter().take(MAX_AT).cloned().collect();
    let hidden = at.len().saturating_sub(MAX_AT) as u64 + more;
    if hidden > 0 {
        parts.push(format!("+{hidden}"));
    }
    parts.join(",")
}

pub const MAX_AT: usize = 8;

pub fn diag_body(diag: &Diag, count: u64) -> String {
    let mut body = String::new();
    body.push_str(diag.code.as_ref());
    if let Some(loc) = loc_display(&diag.where_) {
        body.push_str(" @ ");
        body.push_str(&loc);
    }
    if count > 1 {
        body.push_str(&format!(" x{count}"));
    }
    if !diag.detail.is_empty() {
        body.push_str(": ");
        body.push_str(&diag.detail);
    }
    body
}

fn strip_ansi(text: &str) -> String {
    if !text.contains('\x1b') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MinLevel {
    Quiet,

    Normal,

    Verbose,
}

impl MinLevel {
    pub fn passes(self, severity: Severity) -> bool {
        match self {
            MinLevel::Quiet => !matches!(severity, Severity::Info | Severity::Verbose),
            MinLevel::Normal => severity != Severity::Verbose,
            MinLevel::Verbose => true,
        }
    }

    pub fn from_level_value(value: Option<&str>) -> Self {
        crate::level::LogLevel::from_value_or_default(value).min_level()
    }
}

enum LogMsg {
    Line(String),
    Flush(std::sync::mpsc::SyncSender<()>),
    Shutdown,
}

struct JsonlSink {
    tx: std::sync::mpsc::SyncSender<LogMsg>,
    dropped: AtomicU64,
}

impl Drop for JsonlSink {
    fn drop(&mut self) {
        let _ = self.tx.send(LogMsg::Shutdown);
    }
}

const JSONL_QUEUE: usize = 65536;

const JSONL_BUF: usize = 256 * 1024;

pub struct ConsoleOptions {
    pub color: bool,

    pub min: MinLevel,

    pub live: bool,

    pub recent_cap: usize,

    pub file: Option<JsonlFile>,
}

impl Default for ConsoleOptions {
    fn default() -> Self {
        Self {
            color: true,
            min: MinLevel::Normal,
            live: true,
            recent_cap: 0,
            file: None,
        }
    }
}

type DynWrite = Box<dyn Write + Send>;

struct AggEntry {
    severity: Severity,
    count: u64,
    first_secs: f64,
    code: String,
    loc: String,
    detail: String,

    cached_line: String,
}

#[derive(Clone)]
pub struct ConsoleHandle(pub Arc<Mutex<Console>>);

impl std::fmt::Debug for ConsoleHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConsoleHandle")
            .field("entries", &self.0.lock().map(|c| c.agg_len()).unwrap_or(0))
            .finish()
    }
}

impl ConsoleHandle {
    pub fn new(console: Console) -> Self {
        Self(Arc::new(Mutex::new(console)))
    }

    fn with_lock<R>(&self, f: impl FnOnce(&mut Console) -> R) -> Option<R> {
        let mut console = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Some(f(&mut console))
    }

    pub fn emit_diag(&self, diag: &Diag) {
        self.with_lock(|console| console.emit_diag(diag, 1));
    }

    pub fn emit_diag_counted(&self, diag: &Diag, count: u64) {
        self.with_lock(|console| console.emit_diag(diag, count));
    }

    pub fn emit_facade(&self, level: FacadeLevel, target: &str, message: &str) {
        self.with_lock(|console| console.emit_facade(level, target, message));
    }

    pub fn emit_facade_console_only(&self, level: FacadeLevel, target: &str, message: &str) {
        self.with_lock(|console| console.emit_facade_console_only(level, target, message));
    }

    pub fn emit_host(&self, level: HostLevel, channel: &str, message: &str) {
        self.with_lock(|console| console.emit_host(level, channel, message));
    }

    pub fn recent_snapshot(&self) -> Vec<String> {
        self.with_lock(|console| console.recent_snapshot())
            .unwrap_or_default()
    }

    pub fn clear_recent(&self) {
        self.with_lock(|console| console.clear_recent());
    }

    pub fn summary_lines(&self) -> Vec<String> {
        self.with_lock(|console| console.summary_lines())
            .unwrap_or_default()
    }

    pub fn flush(&self) {
        self.with_lock(|console| console.flush());
    }
}

impl crate::sink::LogSink for ConsoleHandle {
    fn emit(&mut self, diag: &Diag) -> io::Result<()> {
        ConsoleHandle::emit_diag(self, diag);
        Ok(())
    }
}

pub fn facade_line_to_stderr(level: FacadeLevel, target: &str, message: &str) {
    let body = format!("{target}: {message}");
    let line = format_line(
        elapsed_secs(),
        facade_word(level),
        facade_color(level),
        "log-facade",
        &body,
        resolve_color(),
    );
    let _ = std::io::stderr().lock().write_all(line.as_bytes());
    let _ = std::io::stderr().lock().write_all(b"\n");
}
