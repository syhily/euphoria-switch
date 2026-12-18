use super::*;

pub struct Console {
    pub(super) opts: ConsoleOptions,
    pub(super) out: DynWrite,
    pub(super) seen: HashMap<Box<str>, AggEntry>,
    pub(super) recent: VecDeque<String>,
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

    pub(super) fn write_line(&mut self, line: String, flush: bool) {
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

    pub(super) fn emit_facade_inner(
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
