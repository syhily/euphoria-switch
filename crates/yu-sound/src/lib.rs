#![deny(unsafe_code)]

mod acm;
pub mod decode;
pub mod error;
mod host;
mod loader;
pub mod meta;
pub mod mixer;
pub mod movie;
pub mod path;
pub mod state;
pub mod stream;

pub use host::SoundHost;
pub use loader::MemoryLoader;
pub use loader::SoundLoader;
pub use meta::AudioMeta;
pub use state::DecodeStats;
pub use state::FileType;
pub use state::Layer;
pub use state::PlayState;
pub use state::PrewarmedStream;
pub use state::QueryField;
pub use state::SoundCommand;
pub use state::SoundState;
