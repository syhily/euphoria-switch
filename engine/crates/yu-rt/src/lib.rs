#![allow(clippy::result_large_err)]
#![forbid(unsafe_code)]

pub mod case_tables;
pub mod code;
pub mod cp932_text;
pub mod diag;
pub mod dialog;
pub mod event;
pub mod expr;
pub mod hash;
mod image;
pub mod input;
pub mod json;
mod other;
pub mod rng;
pub mod scriptpos;
pub mod semantics;
pub mod sysvar;
pub mod sysvar_abi;
pub mod tables;
pub mod task;
pub mod text;
pub mod translation;
pub mod value;
pub mod vm;
pub mod ycd;

pub use event::VmEvent;
pub use input::{InputState, InputTimeline};
pub use tables::{BootTables, TableSet};
pub use task::{ChainReport, TaskSeed};
pub use text::{TextSnapshot, TextState};
pub use value::{ElemType, Value, VarRef, VarSpace};
pub use vm::{BootConfig, HostClock, HostLocalTime, Vm, VmError};
pub use yu_format::text::{CodecConfig, DisplayConfig, TunnelTable};
pub use yu_format::Codec;
pub use yu_log::Diag;

#[cfg(test)]
pub(crate) mod test_evidence;
