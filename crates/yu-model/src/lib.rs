#![allow(clippy::result_large_err)]
#![forbid(unsafe_code)]

pub mod clock;
pub mod code;
pub mod cp932_text;
pub mod diag;
pub mod event;
pub mod expr;
pub mod hash;
pub mod input;
pub mod json;
pub mod sysvar_abi;
pub mod tables;
pub mod text;
pub mod value;

pub use clock::HostClock;
pub use clock::HostLocalTime;
pub use yu_diag::Diag;
