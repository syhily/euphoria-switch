mod access;
pub(crate) mod audio;
mod boot;
pub(crate) mod clock;
mod font;
mod input;
pub(crate) mod input_track;
mod lifecycle;
pub(crate) mod lifecycle_state;
mod movie;
pub(crate) mod movie_audio;
mod options;
pub(crate) mod render_track;
mod report;
pub(crate) mod report_track;
mod screen;
pub(crate) mod script_prefetch;
mod sound;
mod startup;
pub(crate) mod subtitle_track;
pub(crate) mod text_state;
mod tick;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

pub use clock::RealtimeClock;
pub use font::DEFAULT_HOST_FONT_FAMILY;
pub use font::preferred_host_font_choice;
pub use input::expire_input_pulses;
pub use input::write_input_timeline;
pub use options::AudioOut;
pub use options::EngineOptions;
pub use options::FontChoice;
pub use options::FrameReport;
pub use options::Lifecycle;
pub use options::RenderSink;
pub use options::RenderedFrame;
pub use options::connect_command_text;
pub use options::text_paint;
use yu_gfx::GfxState;
use yu_render::core::Surface;
use yu_save::SaveHost;
use yu_vm::Vm;

use crate::engine::audio::Audio;
use crate::engine::input_track::InputTrack;
use crate::engine::lifecycle_state::LifecycleState;
use crate::engine::movie_audio::MovieAudio;
use crate::engine::render_track::RenderTrack;
use crate::engine::report_track::ReportTrack;
use crate::engine::script_prefetch::ScriptPrefetch;
use crate::engine::subtitle_track::SubtitleTrack;
use crate::engine::text_state::EngineText;
use crate::project::Project;

pub struct Engine {
    pub(crate) project: Project,

    pub(crate) opts: EngineOptions,

    pub(crate) identity: crate::identity::Identity,

    pub vm: Option<Vm>,

    pub state: Option<Rc<RefCell<GfxState>>>,

    pub(crate) save_host: Option<SaveHost>,

    pub(crate) clock: RealtimeClock,

    pub frame: u64,

    pub(crate) capture_bridge: Option<crate::capture::SharedCapture>,

    pub(crate) auxiliary_store: Rc<RefCell<yu_render::core::TextureStore>>,

    pub(super) text: EngineText,

    pub(crate) audio: Audio,

    pub(crate) movie_audio: MovieAudio,

    pub(super) input: InputTrack,

    pub render: RenderTrack,

    pub(super) report: ReportTrack,

    pub(super) prefetch: ScriptPrefetch,

    pub(super) subtitles: SubtitleTrack,

    pub(super) lifecycle: LifecycleState,
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.audio.finish_sound_prewarm();
        self.finish_movie_audio("process exit");

        log::logger().flush();
    }
}

pub(crate) type RenderOutputCache = Option<(Arc<Surface>, Arc<yu_render::core::RenderReport>)>;

const SUBTITLE_KEY: &[u8] = b":subtitle/current";
