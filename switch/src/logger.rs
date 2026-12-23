use std::fs;
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;

use log::LevelFilter;

use crate::SWITCH_DIAG_DIR;

pub const fn debug_logging_enabled() -> bool {
    cfg!(debug_assertions)
}

pub struct FileLogger {
    file: Mutex<File>,
    level: LevelFilter,
}

impl FileLogger {
    pub fn create(path: &Path, level: LevelFilter) -> std::io::Result<Self> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let file = fs::OpenOptions::new().create(true).append(true).open(path)?;
        Ok(Self {
            file: Mutex::new(file),
            level,
        })
    }

    pub fn level(&self) -> LevelFilter {
        self.level
    }
}

impl log::Log for FileLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= self.level
    }

    fn log(&self, record: &log::Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let mut guard = self.file.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let _ = writeln!(guard, "[{}][{}] {}", record.level(), record.target(), record.args());
        let _ = guard.flush();
    }

    fn flush(&self) {
        if let Ok(mut guard) = self.file.lock() {
            let _ = guard.flush();
        }
    }
}

pub fn init_default() {
    if !debug_logging_enabled() {
        log::set_max_level(LevelFilter::Off);
        return;
    }
    let path = std::env::var_os("EUPHORIA_SWITCH_LOG")
        .map_or_else(|| Path::new(SWITCH_DIAG_DIR).join("switch.log"), PathBuf::from);
    init_at(&path, LevelFilter::Info);
}

pub fn init_at(path: &Path, level: LevelFilter) {
    if !debug_logging_enabled() {
        log::set_max_level(LevelFilter::Off);
        return;
    }
    if let Ok(logger) = FileLogger::create(path, level) {
        if log::set_boxed_logger(Box::new(logger)).is_ok() {
            log::set_max_level(level);
        } else {
            log::set_max_level(LevelFilter::Off);
        }
    } else {
        log::set_max_level(LevelFilter::Off);
    }
}
