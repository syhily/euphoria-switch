#![deny(unsafe_code)]
mod acm;
pub mod decode;
pub mod error;
mod host;
pub mod meta;
pub mod mixer;
pub mod movie;
pub mod path;
pub mod state;
pub mod stream;

pub use host::SoundHost;
pub use meta::AudioMeta;
pub use mixer::SoundMixer;
pub use state::FileType;
pub use state::Layer;
pub use state::PcmStats;
pub use state::PlayState;
pub use state::PrewarmedStream;
pub use state::QueryField;
pub use state::SoundCommand;
pub use state::SoundState;
use yu_diag::Diag;

pub trait SoundLoader: Send {
    fn load(&self, name: &[u8]) -> Result<Option<Vec<u8>>, Diag>;
}
#[derive(Default)]
pub struct MemoryLoader {
    files: std::collections::BTreeMap<Vec<u8>, Vec<u8>>,
}
impl MemoryLoader {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, name: impl Into<Vec<u8>>, bytes: impl Into<Vec<u8>>) {
        self.files.insert(name.into(), bytes.into());
    }
}
impl SoundLoader for MemoryLoader {
    fn load(&self, name: &[u8]) -> Result<Option<Vec<u8>>, Diag> {
        Ok(self.files.get(name).cloned())
    }
}
