use std::sync::Arc;
use std::sync::Mutex;

use yu_sound::SoundState;

pub trait AudioOut {
    fn attach(&mut self, state: Arc<Mutex<SoundState>>);

    fn detach(&mut self);

    fn latency_ms(&self) -> u32 {
        0
    }

    fn set_suspended(&mut self, _suspended: bool) {}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Soft,
    #[cfg(feature = "wgpu-backend")]
    Wgpu,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifecycle {
    Running,
    Finished,
    Exited { restart: bool },
}

impl Lifecycle {
    #[must_use]
    pub const fn is_terminal(self) -> bool {
        !matches!(self, Lifecycle::Running)
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Lifecycle::Running => "running",
            Lifecycle::Finished => "finished",
            Lifecycle::Exited { .. } => "exited",
        }
    }

    #[must_use]
    pub const fn restart(self) -> bool {
        matches!(self, Lifecycle::Exited { restart: true })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FontChoice {
    #[default]
    Script,
    Family(String),
    HostFont(usize),
}
