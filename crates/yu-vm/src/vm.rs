mod access;
mod boot;
mod config;
mod decode;
mod events;
mod font_literals;
pub mod frames;
pub mod handlers;
pub mod plan;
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
use yu_model::event::VmEvent;

impl Vm {
    pub fn input_settings(&self) -> &yu_model::input::InputSettings {
        self.input.settings()
    }
    pub(crate) fn emit(&mut self, ev: VmEvent) {
        match &ev {
            VmEvent::FrameStart { .. } | VmEvent::FrameEnd { .. } | VmEvent::Text { .. } => {
                if let Some(host) = self.graphics_host.as_mut() {
                    host.apply_event(&ev);
                }
            }
            VmEvent::DomainCall { domain, .. } => {
                if matches!(
                    domain,
                    yu_model::event::Domain::Graphics
                        | yu_model::event::Domain::Window
                        | yu_model::event::Domain::Menu
                        | yu_model::event::Domain::Movie
                        | yu_model::event::Domain::System
                ) && let Some(host) = self.graphics_host.as_mut()
                {
                    host.apply_event(&ev);
                }
                if *domain == yu_model::event::Domain::Sound
                    && let Some(host) = self.sound_host.as_mut()
                {
                    host.apply_event(&ev);
                }
                if matches!(domain, yu_model::event::Domain::Save | yu_model::event::Domain::File)
                    && let Some(host) = self.save_host.as_mut()
                {
                    host.apply_event(&ev);
                }
            }
        }
    }
}

const DECODE_CACHE_CAP: usize = 32_768;

impl Vm {
    pub fn set_graphics_host(&mut self, host: Box<dyn yu_model::event::GraphicsHost>) {
        self.graphics_host = Some(host);
        self.vertical_text_active = None;
    }

    pub fn set_movie_host(&mut self, host: Box<dyn yu_model::event::MovieHost>) {
        self.movie_host = Some(host);
    }

    pub fn movie_host_mut(&mut self) -> Option<&mut (dyn yu_model::event::MovieHost + 'static)> {
        self.movie_host.as_deref_mut()
    }

    pub fn set_sound_host(&mut self, host: Box<dyn yu_model::event::SoundHost>) {
        self.sound_host = Some(host);
    }

    pub fn set_save_host(&mut self, host: Box<dyn yu_model::event::SaveHost>) {
        self.save_host = Some(host);
    }
}
