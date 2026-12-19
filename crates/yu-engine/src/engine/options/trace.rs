use std::collections::HashSet;
use std::path::PathBuf;

use yu_gfx::GfxTraceConfig;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrameSelection {
    pub all: bool,
    pub frames: HashSet<u64>,
}

impl Default for FrameSelection {
    fn default() -> Self {
        Self {
            all: true,
            frames: HashSet::new(),
        }
    }
}

impl FrameSelection {
    pub fn from_env_value(raw: &str) -> Self {
        if raw.trim() == "all" {
            return Self::default();
        }
        Self {
            all: false,
            frames: raw
                .split(',')
                .filter_map(|item| item.trim().parse::<u64>().ok())
                .collect(),
        }
    }

    #[must_use]
    pub fn contains(&self, frame: u64) -> bool {
        self.all || self.frames.contains(&frame)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraceConfig {
    pub command_trace: Option<PathBuf>,
    pub command_coverage: Option<PathBuf>,
    pub command_trace_frames: Option<u64>,
    pub command_trace_vm: bool,
    pub command_trace_state_vm: bool,
    pub frame_digest: Option<PathBuf>,
    pub vm_digest: Option<PathBuf>,
    pub vm_dump_dir: Option<PathBuf>,
    pub frame_dump_dir: Option<PathBuf>,
    pub frame_dump_selection: FrameSelection,
    pub event_capacity: Option<usize>,
    pub command_limit: Option<u64>,
    pub preload_file: Option<PathBuf>,
    pub gfx: GfxTraceConfig,
}

impl Default for TraceConfig {
    fn default() -> Self {
        Self::from_env()
    }
}

impl TraceConfig {
    pub fn from_env() -> Self {
        Self {
            command_trace: std::env::var_os("EUPHORIA_COMMAND_TRACE").map(PathBuf::from),
            command_coverage: std::env::var_os("EUPHORIA_COMMAND_COVERAGE").map(PathBuf::from),
            command_trace_frames: std::env::var("EUPHORIA_COMMAND_TRACE_FRAMES")
                .ok()
                .and_then(|v| v.trim().parse().ok()),
            command_trace_vm: std::env::var_os("EUPHORIA_COMMAND_TRACE_VM").is_some(),
            command_trace_state_vm: std::env::var_os("EUPHORIA_COMMAND_TRACE_STATE_VM").is_some(),
            frame_digest: std::env::var_os("EUPHORIA_FRAME_DIGEST").map(PathBuf::from),
            vm_digest: std::env::var_os("EUPHORIA_VM_DIGEST").map(PathBuf::from),
            vm_dump_dir: std::env::var_os("EUPHORIA_VM_DUMP_DIR").map(PathBuf::from),
            frame_dump_dir: std::env::var_os("EUPHORIA_FRAME_DUMP_DIR").map(PathBuf::from),
            frame_dump_selection: std::env::var("EUPHORIA_FRAME_DUMP_FRAMES")
                .ok()
                .map(|value| FrameSelection::from_env_value(&value))
                .unwrap_or_default(),
            event_capacity: std::env::var("EUPHORIA_EVENT_CAPACITY")
                .ok()
                .and_then(|value| value.trim().parse().ok()),
            command_limit: std::env::var("EUPHORIA_VM_COMMAND_LIMIT")
                .ok()
                .and_then(|value| value.trim().parse().ok()),
            preload_file: std::env::var_os("EUPHORIA_PRELOAD_FILE").map(PathBuf::from),
            gfx: GfxTraceConfig::from_env(),
        }
    }

    #[must_use]
    pub fn enabled(&self) -> bool {
        self.command_trace.is_some() || self.command_coverage.is_some()
    }

    #[must_use]
    pub fn dumps_frame(&self, frame: u64) -> bool {
        self.frame_dump_selection.contains(frame)
    }
}
