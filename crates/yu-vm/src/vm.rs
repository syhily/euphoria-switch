mod access;
mod boot;
pub mod clock;
mod config;
pub mod cursor;
mod decode;
pub mod decode_cache;
pub mod dialogs;
pub mod env;
mod events;
pub mod exec_frames;
mod font_literals;
pub mod frames;
pub mod handlers;
pub mod hosts;
pub mod inputs;
pub mod media;
pub mod outbox;
pub mod plan;
pub mod plans;
pub mod reports;
pub mod scratch;
pub mod screens;
pub mod script_text;
pub mod settings;
mod state;
mod step;
mod table_set;
mod task_executor;
mod tasks;
mod vars;
mod vertical_text;

pub use config::BootConfig;
pub use config::HostLocalTime;
pub use config::HostPaths;
pub use config::MoviePlayerState;
pub use config::VmError;
pub use decode::take_skip_flag;
pub use frames::Cmd;
pub use frames::CmdWindow;
pub use frames::ExecState;
pub use frames::GosubFrame;
pub use frames::HostClock;
pub use frames::IfFrame;
pub use frames::LabelTarget;
pub use frames::LoopFrame;
pub use frames::VaractPlan;
pub(crate) use frames::canonical_loop_limit;
pub use frames::loop_continues;
pub use handlers::HandlerKind;
pub use state::Vm;
pub use table_set::TableSet;

impl Vm {}

impl Vm {
    pub fn set_graphics_host(&mut self, host: Box<dyn yu_model::event::GraphicsHost>) {
        self.hosts.graphics_host = Some(host);
        self.script_text.vertical_text_active = None;
    }
}
