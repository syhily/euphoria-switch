mod task_executor;
pub struct Vm {
    src: Box<dyn yu_vfs::DataSource>,

    aux: Option<Box<dyn yu_vfs::DataSource>>,
    tables: TableSet,

    semantics: crate::semantics::SemanticProfile,
    data_loose: bool,

    pub(crate) label_cache: rustc_hash::FxHashMap<(u32, u32), LabelTarget>,
    scheduler: Scheduler,
    store: VariableStore,

    exec: rustc_hash::FxHashMap<String, Box<ExecState>>,

    exec_slot: Option<(String, Box<ExecState>)>,

    exec_slot_seq: u64,
    input: InputState,
    binding: InputBinding,

    graphics_host: Option<Box<dyn crate::event::GraphicsHost>>,

    sound_host: Option<Box<dyn crate::event::SoundHost>>,

    save_host: Option<Box<dyn crate::event::SaveHost>>,

    scriptpos_wire: crate::scriptpos::ScriptPosWire,

    registry_host: Option<Box<dyn crate::event::RegistryHost>>,
    events: Vec<VmEvent>,
    diags: Vec<Diag>,
    pending_effects: Vec<Effect>,
    script_errors: Vec<String>,
    frame: u64,
    now_ms: u32,

    live_clock: Option<HostClock>,
    start_ms: u32,

    local_time: Option<HostLocalTime>,
    frame_ms: u32,
    fps: u32,
    skip: bool,
    sys_count: u16,

    text_total: i64,
    screen: (u32, u32),
    debug_mode: bool,
    argv: Vec<Vec<u8>>,
    screen_color: u32,
    paths: HostPaths,

    save_root: Option<std::path::PathBuf>,
    system_root: Option<std::path::PathBuf>,
    media_readonly: bool,
    os_sound: bool,
    dx_mode: u32,

    math3d_position_scale: f64,
    window_init_pos: i64,

    save_path_type: i64,

    disk_free_bytes: Option<u64>,

    rng: crate::rng::Mt19937,
    record_events: bool,
    record_command_state: bool,
    command_state_fingerprint: Option<(u64, String)>,
    command_limit: Option<u64>,

    handler_of: Vec<crate::vm::handlers::HandlerKind>,

    param_plans: Vec<Vec<(usize, crate::expr::ParamTy)>>,
    param_names: Vec<Rc<[String]>>,

    compiled: Vec<Option<CompiledScript>>,

    eval_scratch: Vec<crate::expr::Slot>,

    str_scratch: Vec<u8>,

    call_ret_scratch: Vec<(u8, Value)>,

    domain_args_scratch: Vec<crate::event::ArgValue>,

    decode_cache: rustc_hash::FxHashMap<u64, Vec<DecodedWindow>>,
    decode_cache_entries: usize,
    texts: BTreeMap<String, Vec<u8>>,

    text: crate::text::TextState,

    text_layer_probe: Option<Box<dyn FnMut(&[u8]) -> Option<(i64, i64)>>>,

    script_codec: yu_format::Codec,

    sjis_lead_remap: Option<u16>,

    name_codec: yu_format::Codec,

    display: DisplayConfig,

    pub(crate) translation: Option<crate::translation::TranslationTable>,

    menu_code: i64,

    window_exec_max: i64,
    window_exec_min: i64,
    window_exec_close: i64,

    window_exec_caption: i64,
    executed: u64,

    command_hits: CommandHits,
    unfused: bool,

    hit_mark: Vec<u64>,

    prof_commands: bool,

    prof_ns: Vec<u64>,

    prof_calls: u64,
    fused_commands: Option<usize>,
    aot_stats: AotStats,
    native_profile: Option<Box<NativeProfile>>,
    #[cfg(yu_aot)]
    archive_compatible: std::cell::OnceCell<bool>,

    prof_sample: u64,

    prof_hits: Vec<u64>,

    globals_restore: Vec<GlobalRestore>,

    last_global_restore: Vec<Option<u64>>,

    varact_calls: u64,
    varact_init_calls: u64,
    varact_type_calls: u64,
    restore_skips: u64,
    restore_rows: u64,

    prof_varact_sites: BTreeMap<(u32, u32), u64>,

    prof_sites: rustc_hash::FxHashMap<(u8, u32, u32), u64>,

    varact_ops: [u64; 8],

    varact_bytes: u64,

    script_slot_hits: u64,

    script_error_reported: bool,

    dialogs: Vec<crate::dialog::DialogRequest>,
    next_dialog_id: u64,

    clipboard: Vec<u8>,

    pub(crate) other: Option<crate::other::State>,

    drop_files: Vec<Vec<u8>>,

    last_text_lines: usize,

    command_enable: Vec<u8>,
    unimplemented_cmds: BTreeMap<String, u64>,
    unimplemented_reported: std::collections::BTreeSet<String>,

    aligned_stub_reported: std::collections::BTreeSet<String>,

    taskinfo_type_reported: std::collections::BTreeSet<String>,

    window_payload_reported: std::collections::BTreeSet<(u32, u32, u16)>,

    event_capacity: usize,

    events_dropped: u64,

    cur_script: u32,
    cur_pc: u32,

    pub(crate) cur_task: String,

    cur_task_seq: u64,

    task_view: Vec<TaskView>,

    asset_size_cache: FxHashMap<Vec<u8>, Option<(u32, u32)>>,

    movie_meta_cache: FxHashMap<Vec<u8>, Option<crate::event::MovieInfo>>,

    movie: MovieState,

    movie_host: Option<Box<dyn crate::event::MovieHost>>,
}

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
