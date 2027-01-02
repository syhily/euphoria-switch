use yu_model::value::VariableStore;

use crate::task::Scheduler;
use crate::vm::TableSet;
use crate::vm::clock::Clock;
use crate::vm::cursor::Cursor;
use crate::vm::decode_cache::DecodeCache;
use crate::vm::dialogs::Dialogs;
use crate::vm::env::Env;
use crate::vm::exec_frames::ExecFrames;
use crate::vm::hosts::Hosts;
use crate::vm::inputs::Inputs;
use crate::vm::media::Media;
use crate::vm::outbox::Outbox;
use crate::vm::plans::Plans;
use crate::vm::reports::Reports;
use crate::vm::scratch::Scratch;
use crate::vm::screens::Screens;
use crate::vm::script_text::ScriptText;
use crate::vm::settings::Settings;

pub(crate) type TextLayerProbe = Box<dyn FnMut(&[u8]) -> Option<(i64, i64)>>;
pub struct Vm {
    pub(super) src: Box<dyn yu_vfs::DataSource>,

    pub(super) aux: Option<Box<dyn yu_vfs::DataSource>>,

    pub(super) tables: TableSet,

    pub(super) scheduler: Scheduler,

    pub(super) store: VariableStore,

    pub(super) math3d_position_scale: f64,

    pub(super) rng: crate::rng::Mt19937,

    pub hosts: Hosts,

    pub clock: Clock,

    pub scratch: Scratch,

    pub plans: Plans,

    pub script_text: ScriptText,

    pub screens: Screens,

    pub env: Env,

    pub settings: Settings,

    pub media: Media,

    pub dialogs: Dialogs,

    pub reports: Reports,

    pub outbox: Outbox,

    pub cursor: Cursor,

    pub exec_frames: ExecFrames,

    pub inputs: Inputs,

    pub decode_cache: DecodeCache,
}
