mod vm_group;
pub use vm_group::Vm;

mod config;
pub use config::{BootConfig, HostLocalTime, HostPaths, MovieState, VmError};
pub mod frames;
mod table_set;
pub(crate) use frames::canonical_loop_limit;
pub use frames::{
    loop_continues, AotStats, Cmd, CmdWindow, CommandHits, ExecState, GosubFrame, HostClock,
    IfFrame, LabelTarget, LoopFrame, NativeProfile, VaractPlan,
};
pub use table_set::TableSet;
mod decode;
pub use decode::take_skip_flag;
use decode::{build_param_plans, DecodedWindow, GlobalRestore};
mod vars;
use vars::VmAccess;
mod access;
mod boot;
mod events;
mod hosts;
mod profile;
mod step;
mod tasks;

use std::collections::BTreeMap;

use rustc_hash::FxHashMap;
use std::rc::Rc;
use std::time::Instant;

use yu_diag::{Boundary, Diag};
use yu_format::text::{CodecConfig, DisplayConfig};

use crate::event::VmEvent;
use crate::expr::{Evaluator, LValue, VarAccess};
use crate::input::{InputBinding, InputState, InputTimeline};
use crate::tables::{VarRecord, WindowRec};
use crate::task::{
    ChainReport, Effect, Scheduler, StepOutcome, TaskExecutor, TaskNode, TaskSeed, TaskView,
    MAIN_TASK_ID,
};
use crate::value::{ElemType, Value, VarRef, VarSpace, VariableStore};
use crate::{code, diag};

use plan::{CompiledScript, IntExpr, Op};

pub mod handlers;
pub mod plan;
pub use handlers::HandlerKind;

pub const DEFAULT_EVENT_CAPACITY: usize = 1 << 20;

const GLOBAL_RESTORE_KEYS: usize = 1 << 12;

const DECODE_CACHE_CAP: usize = 200_000;

impl From<Diag> for VmError {
    fn from(d: Diag) -> Self {
        if matches!(d.severity, yu_diag::Severity::Fatal) {
            VmError::Fatal(d)
        } else {
            VmError::Diag(d)
        }
    }
}

impl std::fmt::Display for VmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VmError::Fatal(d) | VmError::Diag(d) => write!(f, "{d}"),
        }
    }
}

pub type NativeSite = (u32, u32);
