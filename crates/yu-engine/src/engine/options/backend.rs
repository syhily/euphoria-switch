use std::sync::Arc;
use std::sync::Mutex;

use yu_sound::SoundState;
use yu_vfs::ChecksumPolicy;

use crate::Failure;

pub trait AudioOut {
    fn attach(&mut self, state: Arc<Mutex<SoundState>>);

    fn detach(&mut self);

    fn latency_ms(&self) -> u32 {
        0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Soft,
    Wgpu,
}

impl Backend {
    pub fn parse(value: &str) -> Result<Self, Failure> {
        match value.trim().to_ascii_lowercase().as_str() {
            "soft" => Ok(Self::Soft),
            "wgpu" => Ok(Self::Wgpu),
            other => Err(Failure::usage(format!(
                "--backend accepts only soft|wgpu, got `{other}`"
            ))),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Backend::Soft => "soft",
            Backend::Wgpu => "wgpu",
        }
    }

    pub const fn code(self) -> u8 {
        match self {
            Backend::Soft => 0,
            Backend::Wgpu => 1,
        }
    }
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

    #[must_use]
    pub const fn host_code(self) -> i32 {
        if self.is_terminal() { 1 } else { 0 }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FontChoice {
    #[default]
    Script,

    Family(String),

    HostFont(usize),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CompatMode {
    #[default]
    Auto,

    Strict,

    Loose,
}

impl CompatMode {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "strict" => Ok(Self::Strict),
            "loose" => Ok(Self::Loose),
            other => Err(format!(
                "unknown compat mode `{other}` (accepts auto|strict|loose only)"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Strict => "strict",
            Self::Loose => "loose",
        }
    }

    pub fn checksum_policy(self) -> ChecksumPolicy {
        match self {
            Self::Auto | Self::Strict => ChecksumPolicy::Strict,
            Self::Loose => ChecksumPolicy::Loose,
        }
    }
}
