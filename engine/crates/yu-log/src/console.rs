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

#[derive(Clone)]
pub struct JsonlFile(Arc<JsonlSink>);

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

impl JsonlFile {
    pub fn create(path: impl AsRef<std::path::Path>) -> io::Result<Self> {
        let file = File::create(path)?;
        let (tx, rx) = std::sync::mpsc::sync_channel::<LogMsg>(JSONL_QUEUE);
        let sink = Arc::new(JsonlSink {
            tx,
            dropped: AtomicU64::new(0),
        });
        let dropped_tail = Arc::clone(&sink);
        std::thread::Builder::new()
            .name("yu-log-jsonl".to_string())
            .spawn(move || {
                let mut out = std::io::BufWriter::with_capacity(JSONL_BUF, file);
                'main: loop {
                    match rx.recv() {
                        Ok(LogMsg::Line(line)) => {
                            let _ = out.write_all(line.as_bytes());
                            let _ = out.write_all(b"\n");
                        }
                        Ok(LogMsg::Flush(ack)) => {
                            let _ = out.flush();
                            let _ = ack.send(());
                            continue;
                        }
                        Ok(LogMsg::Shutdown) | Err(_) => break 'main,
                    }

                    loop {
                        match rx.try_recv() {
                            Ok(LogMsg::Line(line)) => {
                                let _ = out.write_all(line.as_bytes());
                                let _ = out.write_all(b"\n");
                            }
                            Ok(LogMsg::Flush(ack)) => {
                                let _ = out.flush();
                                let _ = ack.send(());
                            }
                            Ok(LogMsg::Shutdown) => break 'main,

                            Err(std::sync::mpsc::TryRecvError::Empty) => break,
                            Err(std::sync::mpsc::TryRecvError::Disconnected) => break 'main,
                        }
                    }
                    let _ = out.flush();
                }
                let dropped = dropped_tail.dropped.load(Ordering::Relaxed);
                if dropped > 0 {
                    let _ = writeln!(
                        out,
                        "{{\"sub\":\"log\",\"level\":\"warn\",\"target\":\"yu-log\",\
                         \"file\":null,\"line\":null,\"message\":\"write queue full, dropped {dropped} lines\"}}"
                    );
                }
                let _ = out.flush();
            })
            .map_err(|error| io::Error::other(format!("failed to start the JSONL writer thread: {error}")))?;
        Ok(Self(sink))
    }

    fn write_owned(&self, line: String) {
        match self.0.tx.try_send(LogMsg::Line(line)) {
            Ok(()) => {}

            Err(std::sync::mpsc::TrySendError::Full(_)) => {
                self.0.dropped.fetch_add(1, Ordering::Relaxed);
            }
            Err(std::sync::mpsc::TrySendError::Disconnected(_)) => {}
        }
    }

    pub(crate) fn write_raw(&self, line: &str) {
        self.write_owned(line.to_string());
    }

    pub fn flush(&self) {
        let (ack_tx, ack_rx) = std::sync::mpsc::sync_channel(0);
        if self.0.tx.send(LogMsg::Flush(ack_tx)).is_ok() {
            let _ = ack_rx.recv_timeout(std::time::Duration::from_millis(1000));
        }
    }

    pub fn write_diag(&self, diag: &Diag) {
        self.write_owned(diag.to_json_line_with_sub("diag"));
    }

    pub fn write_log_line(&self, level: &str, target: &str, message: &str) {
        self.write_owned(crate::facade::json_line(level, target, None, None, message));
    }
}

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

pub struct Console {
    opts: ConsoleOptions,
    out: DynWrite,
    seen: HashMap<Box<str>, AggEntry>,
    recent: VecDeque<String>,
}

impl Console {
    pub fn new(opts: ConsoleOptions) -> Self {
        let recent_cap = opts.recent_cap;
        Self {
            opts,

            out: Box::new(std::io::BufWriter::with_capacity(
                64 * 1024,
                std::io::stderr(),
            )),
            seen: HashMap::new(),
            recent: VecDeque::with_capacity(recent_cap.min(1024)),
        }
    }

    pub fn with_writer(opts: ConsoleOptions, out: DynWrite) -> Self {
        let recent_cap = opts.recent_cap;
        Self {
            opts,
            out,
            seen: HashMap::new(),
            recent: VecDeque::with_capacity(recent_cap.min(1024)),
        }
    }

    pub fn stderr_live(min: MinLevel, recent_cap: usize, file: Option<JsonlFile>) -> Self {
        Self::new(ConsoleOptions {
            color: resolve_color(),
            min,
            live: true,
            recent_cap,
            file,
        })
    }

    pub fn stderr_aggregate(min: MinLevel, file: Option<JsonlFile>) -> Self {
        Self::new(ConsoleOptions {
            color: resolve_color(),
            min,
            live: false,
            recent_cap: 0,
            file,
        })
    }

    fn write_line(&mut self, line: String, flush: bool) {
        let _ = self.out.write_all(line.as_bytes());
        let _ = self.out.write_all(b"\n");
        if flush {
            let _ = self.out.flush();
        }
        if self.opts.recent_cap > 0 {
            let plain = if self.opts.color {
                strip_ansi(&line)
            } else {
                line
            };
            if self.recent.len() == self.opts.recent_cap {
                self.recent.pop_front();
            }
            self.recent.push_back(plain);
        }
    }

    pub fn flush(&mut self) {
        let _ = self.out.flush();
        if let Some(file) = &self.opts.file {
            file.flush();
        }
    }

    pub fn emit_diag(&mut self, diag: &Diag, count: u64) {
        if self.opts.min.passes(diag.severity) {
            if let Some(file) = &self.opts.file {
                file.write_diag(diag);
            }
        }
        let key = format!(
            "{}\u{1f}{}\u{1f}{}",
            diag.code,
            loc_display(&diag.where_).unwrap_or_default(),
            diag.detail
        );
        match self.seen.get_mut(key.as_str()) {
            Some(entry) => {
                entry.count += count;
                entry.cached_line.clear();
            }
            None => {
                let secs = elapsed_secs();
                let loc = loc_display(&diag.where_).unwrap_or_default();
                self.seen.insert(
                    key.into_boxed_str(),
                    AggEntry {
                        severity: diag.severity,
                        count,
                        first_secs: secs,
                        code: diag.code.to_string(),
                        loc: loc.clone(),
                        detail: diag.detail.clone(),
                        cached_line: String::new(),
                    },
                );
            }
        }
        if self.opts.live && self.opts.min.passes(diag.severity) {
            let body = diag_body(diag, count);
            let line = format_line(
                elapsed_secs(),
                severity_word(diag.severity),
                severity_color(diag.severity),
                channel_for_code(diag.code.as_ref()),
                &body,
                self.opts.color,
            );
            self.write_line(
                line,
                matches!(
                    diag.severity,
                    crate::Severity::Fatal
                        | crate::Severity::Recoverable
                        | crate::Severity::Unimplemented
                ),
            );
        }
    }

    pub fn emit_facade(&mut self, level: FacadeLevel, target: &str, message: &str) {
        self.emit_facade_inner(level, target, message, true);
    }

    pub fn emit_facade_console_only(&mut self, level: FacadeLevel, target: &str, message: &str) {
        self.emit_facade_inner(level, target, message, false);
    }

    fn emit_facade_inner(
        &mut self,
        level: FacadeLevel,
        target: &str,
        message: &str,
        write_file: bool,
    ) {
        if write_file {
            if let Some(file) = &self.opts.file {
                file.write_log_line(level.as_str(), target, message);
            }
        }
        let body = format!("{target}: {message}");
        let line = format_line(
            elapsed_secs(),
            facade_word(level),
            facade_color(level),
            "log-facade",
            &body,
            self.opts.color,
        );
        self.write_line(
            line,
            matches!(level, FacadeLevel::Error | FacadeLevel::Warn),
        );
    }

    pub fn emit_host(&mut self, level: HostLevel, channel: &str, message: &str) {
        if !level.passes(self.opts.min) {
            return;
        }
        if let Some(file) = &self.opts.file {
            file.write_log_line(host_level_json(level), channel, message);
        }
        let line = format_line(
            elapsed_secs(),
            host_word(level),
            host_color(level),
            channel,
            message,
            self.opts.color,
        );
        self.write_line(line, matches!(level, HostLevel::Warn | HostLevel::Error));
    }

    pub fn summary_lines(&mut self) -> Vec<String> {
        let min = self.opts.min;
        let mut entries: Vec<&mut AggEntry> = self
            .seen
            .values_mut()
            .filter(|entry| min.passes(entry.severity))
            .collect();
        entries.sort_by(|a, b| {
            b.count
                .cmp(&a.count)
                .then_with(|| a.code.cmp(&b.code))
                .then_with(|| a.loc.cmp(&b.loc))
                .then_with(|| a.detail.cmp(&b.detail))
        });
        entries
            .into_iter()
            .map(|entry| {
                if entry.cached_line.is_empty() {
                    let body = if entry.count > 1 {
                        format!(
                            "{} @ {} x{}: {}",
                            entry.code, entry.loc, entry.count, entry.detail
                        )
                    } else if entry.loc.is_empty() {
                        format!("{}: {}", entry.code, entry.detail)
                    } else {
                        format!("{} @ {}: {}", entry.code, entry.loc, entry.detail)
                    };
                    entry.cached_line = format_line(
                        entry.first_secs,
                        severity_word(entry.severity),
                        severity_color(entry.severity),
                        channel_for_code(&entry.code),
                        &body,
                        self.opts.color,
                    );
                }
                entry.cached_line.clone()
            })
            .collect()
    }

    pub fn agg_len(&self) -> usize {
        self.seen.len()
    }

    pub fn print_summary(&mut self) {
        for line in self.summary_lines() {
            let _ = self.out.write_all(line.as_bytes());
            let _ = self.out.write_all(b"\n");
        }
        self.flush();
    }

    pub fn recent_snapshot(&self) -> Vec<String> {
        self.recent.iter().cloned().collect()
    }

    pub fn clear_recent(&mut self) {
        self.recent.clear();
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{code, Boundary};

    fn gfx_diag() -> Diag {
        Diag::unimplemented("gfx.imageop.unsupported", Boundary::Domain)
            .at(Loc::script("s66", None, 6028, Some("CGACT".to_string())))
            .with_detail("region partly outside source")
    }

    #[test]
    fn line_format_matches_contract() {
        let line = format_line(12.345, "WARN", "33", "gfx", "a.b: c", false);
        assert_eq!(line, "[  +12.345s] WARN  [gfx] a.b: c");
        let line = format_line(0.1023, "INFO", "32", "host", "mounted", false);
        assert_eq!(line, "[   +0.102s] INFO  [host] mounted");
    }

    #[test]
    fn color_wraps_time_dim_and_body_per_level() {
        let line = format_line(1.0, "ERROR", "1;31", "log-facade", "one\ntwo\n", true);
        assert_eq!(
            line,
            "\x1b[90m[   +1.000s]\x1b[0m \x1b[1;1;31mERROR\x1b[0m \x1b[90m[log-facade]\x1b[0m \
             \x1b[1;31mone\x1b[0m\n\x1b[1;31mtwo\x1b[0m\n"
        );
        let warn = format_line(12.345, "WARN", "33", "gfx", "c", true);
        assert!(
            warn.starts_with(
                "\x1b[90m[  +12.345s]\x1b[0m \x1b[1;33mWARN \x1b[0m \x1b[35m[gfx]\x1b[0m \x1b[33mc"
            ),
            "{warn}"
        );
    }

    #[test]
    fn channel_table_covers_namespaces_and_is_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for (prefix, channel) in CHANNELS {
            assert!(seen.insert(*prefix), "duplicate code prefix: {prefix}");
            assert!(!channel.is_empty());
        }
        assert_eq!(channel_for_code("gfx.imageop.region"), "gfx");
        assert_eq!(channel_for_code("rt.cmd.unknown"), "vm");
        assert_eq!(channel_for_code("snd.query.x"), "sound");
        assert_eq!(channel_for_code("mystery.code"), CHANNEL_FALLBACK);
    }

    #[test]
    fn diag_body_carries_loc_and_count() {
        assert_eq!(
            diag_body(&gfx_diag(), 2),
            "gfx.imageop.unsupported @ s66 pc6028 x2: region partly outside source"
        );
        let bare = Diag::info("table.fallback", Boundary::Table).with_detail("hi");
        assert_eq!(diag_body(&bare, 1), "table.fallback: hi");
    }

    #[test]
    fn min_level_gates_only_info() {
        assert!(!MinLevel::Quiet.passes(Severity::Info));
        assert!(MinLevel::Quiet.passes(Severity::Fatal));
        assert!(MinLevel::Quiet.passes(Severity::Recoverable));
        assert!(MinLevel::Quiet.passes(Severity::Unimplemented));
        for s in [
            Severity::Fatal,
            Severity::Recoverable,
            Severity::Unimplemented,
            Severity::Info,
        ] {
            assert!(MinLevel::Normal.passes(s));
        }
        assert_eq!(MinLevel::from_level_value(Some("QUIET")), MinLevel::Quiet);
        assert_eq!(MinLevel::from_level_value(Some("warn")), MinLevel::Quiet);
        assert_eq!(MinLevel::from_level_value(Some("info")), MinLevel::Normal);
        assert_eq!(MinLevel::from_level_value(None), MinLevel::Normal);
    }

    #[test]
    fn console_aggregates_and_summarizes_by_count() {
        let mut console = Console::new(ConsoleOptions {
            live: false,
            ..Default::default()
        });
        console.emit_diag(&gfx_diag(), 1);
        console.emit_diag(&gfx_diag(), 1);
        console.emit_diag(&gfx_diag(), 1);
        let other =
            Diag::recoverable(code::vfs::MISSING, Boundary::Data).with_detail("entry not found");
        console.emit_diag(&other, 1);
        assert_eq!(console.agg_len(), 2);
        let lines = console.summary_lines();
        assert_eq!(lines.len(), 2);
        assert!(
            lines[0].contains("x3"),
            "descending by frequency: {lines:?}"
        );
        assert!(lines[0].contains("[gfx]"));
        assert!(lines[1].contains("vfs.missing"));
    }

    #[test]
    fn live_console_suppresses_info_under_quiet_but_keeps_summary() {
        let mut console = Console::with_writer(
            ConsoleOptions {
                color: false,
                min: MinLevel::Quiet,
                live: true,
                recent_cap: 8,
                file: None,
            },
            Box::new(Vec::<u8>::new()),
        );
        let info = Diag::info("table.fallback", Boundary::Table).with_detail("lifecycle");
        console.emit_diag(&info, 1);
        assert_eq!(
            console.recent_snapshot().len(),
            0,
            "quiet suppresses Info from the console"
        );
        assert_eq!(
            console.agg_len(),
            1,
            "aggregation ignores the threshold (the final summary stays visible)"
        );
        console.emit_diag(&gfx_diag(), 1);
        assert_eq!(console.recent_snapshot().len(), 1);
        assert!(console.recent_snapshot()[0].contains("s66 pc6028"));
        let summary = console.summary_lines();
        assert_eq!(
            summary.len(),
            1,
            "the summary respects the quiet threshold too (Info suppressed)"
        );
        assert!(summary[0].contains("gfx"), "{summary:?}");
    }

    #[test]
    fn normal_level_summary_keeps_everything() {
        let mut console = Console::new(ConsoleOptions {
            color: false,
            min: MinLevel::Normal,
            live: false,
            recent_cap: 0,
            file: None,
        });
        console.emit_diag(&gfx_diag(), 2);
        console.emit_diag(
            &Diag::info("table.fallback", Boundary::Table).with_detail("abi"),
            1,
        );
        let summary = console.summary_lines();
        assert_eq!(
            summary.len(),
            2,
            "the default (info) summary keeps level info"
        );
        assert!(
            summary[0].contains("x2"),
            "descending by frequency: {summary:?}"
        );
    }

    #[test]
    fn live_console_writes_bytes_and_jsonl() {
        let shared = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
        struct Shared(Arc<Mutex<Vec<u8>>>);
        impl Write for Shared {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(buf);
                Ok(buf.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut console = Console::with_writer(
            ConsoleOptions {
                color: false,
                min: MinLevel::Normal,
                live: true,
                recent_cap: 0,
                file: None,
            },
            Box::new(Shared(shared.clone())),
        );
        console.emit_diag(&gfx_diag(), 1);
        console.emit_host(
            HostLevel::Warn,
            "host",
            "wgpu startup failed; falling back to soft backend",
        );
        let text = String::from_utf8(shared.lock().unwrap().clone()).unwrap();
        let mut lines = text.lines();
        let first = lines.next().unwrap();
        assert!(
            first.starts_with("[   +0.000s] UNIMP [gfx] gfx.imageop.unsupported @ s66 pc6028"),
            "{first}"
        );
        let second = lines.next().unwrap();
        assert_eq!(
            second,
            "[   +0.000s] WARN  [host] wgpu startup failed; falling back to soft backend"
        );
        assert!(lines.next().is_none());
    }

    #[test]
    fn jsonl_file_writes_diag_and_log_lines() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("yu-log-test-{}.jsonl", std::process::id()));
        let file = JsonlFile::create(&path).unwrap();
        file.write_diag(&gfx_diag());
        file.write_log_line("info", "host", "data.ypf mounted");

        file.flush();
        let text = std::fs::read_to_string(&path).unwrap();
        let mut lines = text.lines();
        let diag_line = lines.next().unwrap();
        assert!(
            diag_line.starts_with("{\"sub\":\"diag\",\"code\":\"gfx."),
            "{diag_line}"
        );
        let back = Diag::from_json_line(diag_line).unwrap();
        assert_eq!(
            back,
            gfx_diag(),
            "sub prefix does not affect Diag round-trips"
        );
        let log_line = lines.next().unwrap();
        assert_eq!(
            log_line,
            "{\"sub\":\"log\",\"level\":\"info\",\"target\":\"host\",\"file\":null,\"line\":null,\"message\":\"data.ypf mounted\"}"
        );
        drop(file);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn jsonl_respects_min_level_for_verbose() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("yu-log-test-gate-{}.jsonl", std::process::id()));
        let file = JsonlFile::create(&path).unwrap();
        let mut console = Console::new(ConsoleOptions {
            color: false,
            min: MinLevel::Normal,
            live: false,
            recent_cap: 0,
            file: Some(file.clone()),
        });
        let verbose = Diag::new("rt.product.trace", Severity::Verbose, Boundary::Script)
            .with_detail("PRODUCT[COM=3]");
        console.emit_diag(&verbose, 1);
        console.emit_host(HostLevel::Verbose, "host", "frame 60 sample");

        console.emit_facade_console_only(
            crate::facade::FacadeLevel::Warn,
            "fontdb",
            "already written by facade",
        );
        console.flush();
        file.flush();
        assert!(
            std::fs::read_to_string(&path).unwrap().is_empty(),
            "verbose Diag/host lines must not land in JSONL"
        );
        assert_eq!(
            console.agg_len(),
            1,
            "aggregation still counts; the verbose level shows the details"
        );
        let recoverable =
            Diag::recoverable("sv.path.escape", Boundary::Data).with_detail("outside root");
        console.emit_diag(&recoverable, 1);
        console.flush();
        file.flush();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("sv.path.escape"), "{text}");
        assert!(!text.contains("rt.product.trace"), "{text}");
        drop(file);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn at_list_display_caps_and_folds() {
        let at: Vec<String> = (0..10).map(|i| format!("s{i} pc1")).collect();
        assert_eq!(
            at_list_display(&at, 0),
            "s0 pc1,s1 pc1,s2 pc1,s3 pc1,s4 pc1,s5 pc1,s6 pc1,s7 pc1,+2"
        );
        assert_eq!(at_list_display(&["a".to_string()], 3), "a,+3");
    }
}
