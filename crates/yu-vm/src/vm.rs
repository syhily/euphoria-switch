mod state;
pub use state::Vm;
mod task_executor;
impl Vm {
    pub fn input_settings(&self) -> &crate::input::InputSettings {
        self.input.settings()
    }
    pub(crate) fn emit(&mut self, ev: VmEvent) {
        let graphics_relevant = matches!(
            &ev,
            VmEvent::FrameStart { .. }
                | VmEvent::FrameEnd { .. }
                | VmEvent::Text { .. }
                | VmEvent::DomainCall {
                    domain: crate::event::Domain::Graphics | crate::event::Domain::Window | crate::event::Domain::Movie,
                    ..
                }
        );
        let mut consumed_by_host = false;
        if graphics_relevant {
            if let Some(host) = self.graphics_host.as_mut() {
                host.apply_event(&ev);

                consumed_by_host = true;
            }
        }

        if !self.record_events
            && consumed_by_host
            && matches!(
                &ev,
                VmEvent::DomainCall {
                    domain: crate::event::Domain::Graphics | crate::event::Domain::Window,
                    ..
                }
            )
        {
            return;
        }
        let sound_relevant = matches!(
            &ev,
            VmEvent::FrameStart { .. }
                | VmEvent::FrameEnd { .. }
                | VmEvent::DomainCall {
                    domain: crate::event::Domain::Sound,
                    ..
                }
        );
        if sound_relevant {
            if let Some(host) = self.sound_host.as_mut() {
                host.apply_event(&ev);
            }
        }

        let save_relevant = matches!(
            &ev,
            VmEvent::DomainCall {
                domain: crate::event::Domain::Save | crate::event::Domain::File,
                ..
            }
        );
        if save_relevant {
            if let Some(host) = self.save_host.as_mut() {
                host.apply_event(&ev);
            }
        }
        if self.events.len() >= self.event_capacity {
            let batch = (self.event_capacity / 4).max(1);
            let n = batch.min(self.events.len());
            self.events.drain(..n);
            self.events_dropped += n as u64;
        }
        self.events.push(ev);
    }
}

mod config;
pub use config::BootConfig;
pub use config::HostLocalTime;
pub use config::HostPaths;
pub use config::MovieState;
pub use config::VmError;
pub mod frames;
mod table_set;
pub use frames::AotStats;
pub use frames::Cmd;
pub use frames::CmdWindow;
pub use frames::CommandHits;
pub use frames::ExecState;
pub use frames::GosubFrame;
pub use frames::HostClock;
pub use frames::IfFrame;
pub use frames::LabelTarget;
pub use frames::LoopFrame;
pub use frames::NativeProfile;
pub use frames::VaractPlan;
pub(crate) use frames::canonical_loop_limit;
pub use frames::loop_continues;
pub use table_set::TableSet;
mod decode;
use decode::DecodedWindow;
use decode::GlobalRestore;
use decode::build_param_plans;
pub use decode::take_skip_flag;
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
use std::rc::Rc;
use std::time::Instant;

use plan::CompiledScript;
use plan::IntExpr;
use plan::Op;
use rustc_hash::FxHashMap;
use yu_diag::Boundary;
use yu_diag::Diag;
use yu_format::text::CodecConfig;
use yu_format::text::DisplayConfig;

use crate::code;
use crate::diag;
use crate::event::VmEvent;
use crate::expr::Evaluator;
use crate::expr::LValue;
use crate::expr::VarAccess;
use crate::input::InputBinding;
use crate::input::InputState;
use crate::input::InputTimeline;
use crate::tables::VarRecord;
use crate::tables::WindowRec;
use crate::task::ChainReport;
use crate::task::Effect;
use crate::task::MAIN_TASK_ID;
use crate::task::Scheduler;
use crate::task::StepOutcome;
use crate::task::TaskExecutor;
use crate::task::TaskNode;
use crate::task::TaskSeed;
use crate::task::TaskView;
use crate::value::ElemType;
use crate::value::Value;
use crate::value::VarRef;
use crate::value::VarSpace;
use crate::value::VariableStore;

pub mod handlers;
pub mod plan;
pub use handlers::HandlerKind;

pub const DEFAULT_EVENT_CAPACITY: usize = 1 << 20;

const GLOBAL_RESTORE_KEYS: usize = 1 << 12;

const DECODE_CACHE_CAP: usize = 200_000;

pub type NativeSite = (u32, u32);
