mod access;
mod boot;
mod config;
mod decode;
mod events;
mod font_literals;
pub mod frames;
pub mod handlers;
mod hosts;
pub mod plan;
mod profile;
mod profiler;
mod state;
mod step;
mod table_set;
mod task_executor;
mod tasks;
mod vars;

pub use config::BootConfig;
pub use config::HostLocalTime;
pub use config::HostPaths;
pub use config::MoviePlayerState;
pub use config::VmError;
pub use decode::take_skip_flag;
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
pub use handlers::HandlerKind;
pub use profile::CommandProfile;
pub use profile::VaractOpStats;
pub use state::Vm;
pub use table_set::TableSet;
use yu_model::event::VmEvent;

impl Vm {
    pub fn input_settings(&self) -> &yu_model::input::InputSettings {
        self.input.settings()
    }
    pub(crate) fn emit(&mut self, ev: VmEvent) {
        let graphics_relevant = matches!(
            &ev,
            VmEvent::FrameStart { .. }
                | VmEvent::FrameEnd { .. }
                | VmEvent::Text { .. }
                | VmEvent::DomainCall {
                    domain: yu_model::event::Domain::Graphics
                        | yu_model::event::Domain::Window
                        | yu_model::event::Domain::Menu
                        | yu_model::event::Domain::Movie
                        | yu_model::event::Domain::System,
                    ..
                }
        );
        let mut consumed_by_host = false;
        if graphics_relevant && let Some(host) = self.graphics_host.as_mut() {
            host.apply_event(&ev);

            consumed_by_host = true;
        }

        if !self.record_events
            && consumed_by_host
            && matches!(
                &ev,
                VmEvent::DomainCall {
                    domain: yu_model::event::Domain::Graphics
                        | yu_model::event::Domain::Window
                        | yu_model::event::Domain::Menu
                        | yu_model::event::Domain::System,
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
                    domain: yu_model::event::Domain::Sound,
                    ..
                }
        );
        if sound_relevant && let Some(host) = self.sound_host.as_mut() {
            host.apply_event(&ev);
        }

        let save_relevant = matches!(
            &ev,
            VmEvent::DomainCall {
                domain: yu_model::event::Domain::Save | yu_model::event::Domain::File,
                ..
            }
        );
        if save_relevant && let Some(host) = self.save_host.as_mut() {
            host.apply_event(&ev);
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

pub const DEFAULT_EVENT_CAPACITY: usize = 1 << 20;
const DECODE_CACHE_CAP: usize = 32_768;

pub type NativeSite = (u32, u32);
