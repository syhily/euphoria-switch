use std::collections::BTreeMap;
use std::rc::Rc;

use rustc_hash::FxHashMap;
use yu_diag::Diag;
use yu_format::text::DisplayConfig;
use yu_model::event::VmEvent;
use yu_model::input::InputBinding;
use yu_model::input::InputState;
use yu_model::value::Value;
use yu_model::value::VariableStore;

use crate::task::Effect;
use crate::task::Scheduler;
use crate::task::TaskView;
use crate::vm::AotStats;
use crate::vm::CommandHits;
use crate::vm::ExecState;
use crate::vm::HostClock;
use crate::vm::HostLocalTime;
use crate::vm::HostPaths;
use crate::vm::LabelTarget;
use crate::vm::MovieState;
use crate::vm::NativeProfile;
use crate::vm::TableSet;
use crate::vm::decode::DecodedWindow;
use crate::vm::decode::GlobalRestore;
use crate::vm::plan::CompiledScript;

pub(crate) type TextLayerProbe = Box<dyn FnMut(&[u8]) -> Option<(i64, i64)>>;
pub struct Vm {
    pub(super) src: Box<dyn yu_vfs::DataSource>,

    pub(super) aux: Option<Box<dyn yu_vfs::DataSource>>,
    pub(super) tables: TableSet,

    pub(super) semantics: crate::semantics::SemanticProfile,
    pub(super) data_loose: bool,

    pub(crate) label_cache: rustc_hash::FxHashMap<(u32, u32), LabelTarget>,
    pub(super) scheduler: Scheduler,
    pub(super) store: VariableStore,

    pub(super) exec: rustc_hash::FxHashMap<String, Box<ExecState>>,

    pub(super) exec_slot: Option<(String, Box<ExecState>)>,

    pub(super) exec_slot_seq: u64,
    pub(super) input: InputState,
    pub(super) binding: InputBinding,

    pub(super) graphics_host: Option<Box<dyn yu_model::event::GraphicsHost>>,

    pub(super) sound_host: Option<Box<dyn yu_model::event::SoundHost>>,

    pub(super) save_host: Option<Box<dyn yu_model::event::SaveHost>>,

    pub(super) scriptpos_wire: yu_model::scriptpos::ScriptPosWire,

    pub(super) registry_host: Option<Box<dyn yu_model::event::RegistryHost>>,
    pub(super) events: Vec<VmEvent>,
    pub(super) diags: Vec<Diag>,
    pub(super) pending_effects: Vec<Effect>,
    pub(super) script_errors: Vec<String>,
    pub(super) frame: u64,
    pub(super) now_ms: u32,

    pub(super) live_clock: Option<HostClock>,
    pub(super) start_ms: u32,

    pub(super) local_time: Option<HostLocalTime>,
    pub(super) frame_ms: u32,
    pub(super) fps: u32,
    pub(super) skip: bool,
    pub(super) sys_count: u16,

    pub(super) text_total: i64,
    pub(super) screen: (u32, u32),
    pub(super) debug_mode: bool,
    pub(super) argv: Vec<Vec<u8>>,
    pub(super) screen_color: u32,
    pub(super) paths: HostPaths,

    pub(super) save_root: Option<std::path::PathBuf>,
    pub(super) system_root: Option<std::path::PathBuf>,
    pub(super) media_readonly: bool,
    pub(super) os_sound: bool,
    pub(super) dx_mode: u32,

    pub(super) math3d_position_scale: f64,
    pub(super) window_init_pos: i64,

    pub(super) save_path_type: i64,

    pub(super) disk_free_bytes: Option<u64>,

    pub(super) rng: crate::rng::Mt19937,
    pub(super) record_events: bool,
    pub(super) record_command_state: bool,
    pub(super) command_state_fingerprint: Option<(u64, String)>,
    pub(super) command_limit: Option<u64>,

    pub(super) handler_of: Vec<crate::vm::handlers::HandlerKind>,

    pub(super) param_plans: Vec<Vec<(usize, yu_model::expr::ParamTy)>>,
    pub(super) param_names: Vec<Rc<[String]>>,

    pub(super) compiled: Vec<Option<CompiledScript>>,

    pub(super) eval_scratch: Vec<yu_model::expr::Slot>,

    pub(super) str_scratch: Vec<u8>,

    pub(super) call_ret_scratch: Vec<(u8, Value)>,

    pub(super) domain_args_scratch: Vec<yu_model::event::ArgValue>,

    pub(super) decode_cache: rustc_hash::FxHashMap<u64, Vec<DecodedWindow>>,
    pub(super) decode_cache_entries: usize,
    pub(super) texts: BTreeMap<String, Vec<u8>>,

    pub(super) text: yu_model::text::TextState,

    pub(super) text_layer_probe: Option<TextLayerProbe>,

    pub(super) script_codec: yu_format::Codec,

    pub(super) sjis_lead_remap: Option<u16>,

    pub(super) name_codec: yu_format::Codec,

    pub(super) display: DisplayConfig,

    pub(crate) translation: Option<crate::translation::TranslationTable>,

    pub(super) menu_code: i64,

    pub(super) window_exec_max: i64,
    pub(super) window_exec_min: i64,
    pub(super) window_exec_close: i64,

    pub(super) window_exec_caption: i64,
    pub(super) executed: u64,

    pub(super) command_hits: CommandHits,
    pub(super) unfused: bool,

    pub(super) hit_mark: Vec<u64>,

    pub(super) prof_commands: bool,

    pub(super) prof_ns: Vec<u64>,

    pub(super) prof_calls: u64,
    pub(super) fused_commands: Option<usize>,
    pub(super) aot_stats: AotStats,
    pub(super) native_profile: Option<Box<NativeProfile>>,
    #[cfg(yu_aot)]
    pub(super) archive_compatible: std::cell::OnceCell<bool>,

    pub(super) prof_sample: u64,

    pub(super) prof_hits: Vec<u64>,

    pub(super) globals_restore: Vec<GlobalRestore>,

    pub(super) last_global_restore: Vec<Option<u64>>,

    pub(super) varact_calls: u64,
    pub(super) varact_init_calls: u64,
    pub(super) varact_type_calls: u64,
    pub(super) restore_skips: u64,
    pub(super) restore_rows: u64,

    pub(super) prof_varact_sites: BTreeMap<(u32, u32), u64>,

    pub(super) prof_sites: rustc_hash::FxHashMap<(u8, u32, u32), u64>,

    pub(super) varact_ops: [u64; 8],

    pub(super) varact_bytes: u64,

    pub(super) script_slot_hits: u64,

    pub(super) script_error_reported: bool,

    pub(super) dialogs: Vec<crate::dialog::DialogRequest>,
    pub(super) next_dialog_id: u64,

    pub(super) clipboard: Vec<u8>,

    pub(crate) extensions: Option<crate::extensions::State>,

    pub(super) drop_files: Vec<Vec<u8>>,

    pub(super) last_text_lines: usize,

    pub(super) command_enable: Vec<u8>,
    pub(super) unimplemented_cmds: BTreeMap<String, u64>,
    pub(super) unimplemented_reported: std::collections::BTreeSet<String>,

    pub(super) aligned_stub_reported: std::collections::BTreeSet<String>,

    pub(super) taskinfo_type_reported: std::collections::BTreeSet<String>,

    pub(super) window_payload_reported: std::collections::BTreeSet<(u32, u32, u16)>,

    pub(super) event_capacity: usize,

    pub(super) events_dropped: u64,

    pub(super) cur_script: u32,
    pub(super) cur_pc: u32,

    pub(crate) cur_task: String,

    pub(super) cur_task_seq: u64,

    pub(super) task_view: Vec<TaskView>,

    pub(super) asset_size_cache: FxHashMap<Vec<u8>, Option<(u32, u32)>>,

    pub(super) movie_meta_cache: FxHashMap<Vec<u8>, Option<yu_model::event::MovieInfo>>,

    pub(super) movie: MovieState,

    pub(super) movie_host: Option<Box<dyn yu_model::event::MovieHost>>,
}
