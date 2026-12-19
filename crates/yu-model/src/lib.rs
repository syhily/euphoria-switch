#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used)]
pub mod clock;
pub mod code;
pub mod cp932_text;
pub mod diag;
pub mod event;
pub mod expr;
pub mod input;
pub mod json;
pub mod scriptpos;
pub mod sysvar_abi;
pub mod tables;
pub mod text;
pub mod value;

pub use clock::HostClock;
pub use clock::HostLocalTime;
