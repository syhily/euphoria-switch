#![allow(clippy::result_large_err)]

pub mod code;
pub mod codec;
pub mod container;
pub mod image;
pub mod json;
pub mod key;
pub mod movie;
pub mod save;
pub mod script;
pub mod snappy;
pub mod text;
pub mod yser;

pub use codec::Codec;
pub use codec::auto;
