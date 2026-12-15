#![deny(unsafe_code)]
#![allow(clippy::result_large_err)]

pub mod acm;
pub mod decode;
pub mod error;
pub mod host;
pub mod loader;
pub mod meta;
pub mod mixer;
pub mod movie;
pub mod path;
pub mod state;
mod stream;

pub use host::SoundHost;
pub use loader::{MemoryLoader, SoundLoader};
pub use meta::AudioMeta;
pub use state::{
    DecodeStats, FileType, Layer, PlayState, PrewarmedStream, QueryField, SoundCommand, SoundState,
};

#[cfg(test)]
pub(crate) mod test_evidence;
