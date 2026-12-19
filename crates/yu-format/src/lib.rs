#![deny(clippy::unwrap_used, clippy::expect_used)]

pub mod code;
pub mod codec;
pub mod container;
pub mod image;
pub mod json;
pub mod key;
pub mod movie;
pub mod save;
pub mod script;
pub mod text;

pub use codec::Codec;
pub use codec::auto;
