#![allow(clippy::result_large_err)]
#![forbid(unsafe_code)]

pub mod case_tables;
pub mod dialog;
pub mod image;
pub mod other;
pub mod rng;
pub mod scriptpos;
pub mod semantics;
pub mod sysvar;
pub mod task;
pub mod translation;
pub mod vm;

pub use yu_model::{
    code, cp932_text, diag, event, expr, hash, input, json, sysvar_abi, tables, text, value,
};

pub use event::VmEvent;
pub use input::{InputState, InputTimeline};
pub use tables::BootTables;
pub use task::{ChainReport, TaskSeed};
pub use text::{TextSnapshot, TextState};
pub use value::{ElemType, Value, VarRef, VarSpace};
pub use vm::{BootConfig, HostClock, HostLocalTime, TableSet, Vm, VmError};
pub use yu_diag::Diag;
pub use yu_format::text::{CodecConfig, DisplayConfig, TunnelTable};
pub use yu_format::Codec;
