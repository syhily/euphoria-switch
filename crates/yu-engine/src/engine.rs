mod access;
mod startup;

pub struct Engine {
    pub(crate) project: Project,
    pub(crate) opts: EngineOptions,

    pub(crate) identity: crate::identity::Identity,

    pub(crate) uif: Option<crate::uif::UifProfile>,
    pub vm: Option<Vm>,
    pub(crate) graphics_profile: Option<crate::graphics_profile::HostCounters>,
    pub state: Option<Rc<RefCell<GfxState>>>,
    pub(crate) command_text: Rc<RefCell<yu_render::core::TextComposer>>,

    pub(crate) text_applied: usize,
    pub(crate) text_page_seq: u64,
    pub(crate) text_layer_seq: Vec<u8>,

    pub(crate) sound: Option<Arc<Mutex<SoundState>>>,
    pub(crate) sound_prewarm: Option<std::thread::JoinHandle<()>>,

    pub(crate) save_host: Option<SaveHost>,

    pub(crate) sound_diags: Vec<yu_diag::Diag>,

    pub(crate) sound_diags_dropped: u64,

    pub(crate) drained_diags: u64,

    pub(crate) frame_diag_totals: BTreeMap<(String, String, String), FrameDiagTotal>,

    pub(crate) audio: Option<Box<dyn AudioOut>>,

    pub(crate) movie_audio_buf: Vec<i16>,

    pub(crate) movie_audio_file: Option<Vec<u8>>,

    pub(crate) movie_audio_samples: u64,

    pub(crate) movie_audio_track: bool,

    pub(crate) movie_audio_born: bool,

    pub(crate) movie_audio_rate_pending: bool,

    pub(crate) movie_audio_silent_ticks: u32,

    pub(crate) movie_audio_stats_base: yu_sound::movie::MovieAudioStats,

    pub(crate) movie_audio_silent_warned: bool,

    pub(crate) movie_clock: Option<(f64, u64, f64)>,

    pub(crate) clock: RealtimeClock,

    pub(crate) last_clock_drop_ms: u32,
    pub(crate) renderer: Renderer,

    pub(crate) last_render_out: Option<(Arc<Surface>, Arc<RenderReport>, Option<(u64, u32, u32)>)>,
    pub(crate) prefetch_scripts: Vec<u32>,
    pub(crate) prefetch_scripts_scratch: Vec<u32>,
    pub(crate) viewport: Viewport,
    pub frame: u64,
    pub(crate) timeline: InputTimeline,
    pub(crate) held: BTreeSet<String>,

    pub(crate) pressed_for: std::collections::BTreeMap<String, u64>,

    pub(crate) deferred_release: BTreeSet<String>,

    pub(crate) pulses: BTreeSet<String>,
    pub(crate) cursor: (i64, i64),
    pub last_frame: Option<CompositorFrame>,
    pub last_surface: Option<Arc<Surface>>,

    pub(crate) last_screen: Option<(u64, u32, u32)>,
    pub(crate) last_report: FrameReport,
    pub(crate) last_render: Option<Arc<RenderReport>>,

    pub(crate) last_capture_ms: f64,

    pub(crate) last_frame_build_ms: f64,

    pub(crate) last_preload_ms: f64,
    pub(crate) last_preload_assets: u64,
    pub(crate) last_preload_errors: u64,
    pub(crate) tick_history: VecDeque<f64>,
    pub(crate) render_history: VecDeque<f64>,
    pub(crate) boot_ms: f64,
    pub(crate) events_drained: u64,

    pub(crate) command_trace: Option<TraceSink>,

    pub(crate) frame_digest: Option<std::io::BufWriter<std::fs::File>>,

    pub(crate) vm_digest: Option<std::io::BufWriter<std::fs::File>>,

    pub(crate) vm_dump_dir: Option<std::path::PathBuf>,

    pub(crate) frame_dump_dir: Option<std::path::PathBuf>,

    pub(crate) frame_dump_frames: Option<HashSet<u64>>,

    pub(crate) frame_dump_all: bool,
    pub(crate) trace_dropped: u64,

    pub(crate) main_finished: bool,

    pub(crate) restart_requested: bool,

    pub(crate) exited: bool,

    pub(crate) suspended: bool,

    pub(crate) capture_bridge: Option<crate::capture::SharedCapture>,

    pub(crate) subtitles: Option<crate::subtitles::SubtitleStore>,
    pub(crate) subtitles_checked: bool,

    pub(crate) subtitle_raster: Option<crate::subtitles::SubtitleRasterizer>,
    pub(crate) subtitle_raster_failed: bool,

    pub(crate) subtitle_current: Option<(Vec<u8>, usize)>,

    pub(crate) last_movie_av_clock: Option<u64>,
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.finish_sound_prewarm();
        self.finish_movie_audio("process exit");

        log::logger().flush();
    }
}

mod graphics_host;

mod options;
pub use options::AudioOut;
pub use options::Backend;
pub use options::CompatMode;
pub use options::DiagReport;
pub use options::EngineOptions;
pub use options::FontChoice;
use options::FrameDiagTotal;
pub use options::FrameOpSummary;
pub use options::FrameReport;
pub use options::Lifecycle;
use options::MovieAudioDelta;
use options::Probe;
pub use options::RenderedFrame;
use options::Renderer;
pub use options::WaitingTask;
pub use options::connect_command_text;
pub use options::frame_total_to_diag;
pub use options::text_paint;
mod clock;
pub use clock::RealtimeClock;
mod sound;
use sound::VfsSoundLoader;
mod font;
pub use font::apply_patch_font;
mod trace;
use trace::TraceHost;
use trace::TraceSink;
use trace::dump_frame_surface;
use trace::frame_digest_env;
pub use trace::vm_store_text;
use trace::write_frame_digest;
mod boot;
use boot::BootBundle;
use boot::average;
use boot::boot;
use boot::compare_reports;
pub use boot::detect_save_container_version;
use boot::device_options;
pub use boot::first_version_cmp;
use boot::push_history;
mod input;
pub use input::expire_input_pulses;
pub use input::write_input_timeline;
mod lifecycle;
mod movie;
mod report;
mod screen;
mod tick;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashSet;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Instant;

use yu_gfx::CompositorFrame;
use yu_gfx::GfxConfig;
use yu_gfx::GfxHost;
use yu_gfx::GfxState;
use yu_gfx::Op;
use yu_gfx::PassTarget;
use yu_gfx::SizeU32;
use yu_gfx::TextureRef;
use yu_gfx::TextureSampler;
use yu_gfx::Viewport;
use yu_gfx::json;
use yu_gfx::probe_order_from_codes;
use yu_gfx::probe_order_from_codes_v500;
use yu_render::core::RenderPhases;
use yu_render::core::RenderReport;
use yu_render::core::Surface;
use yu_render::core::TextureStore;
use yu_render::core::png;
use yu_render::soft::SoftRenderer;
use yu_render::soft::frame_has_drawable_output;
use yu_render::wgpu::DeviceOptions;
use yu_render::wgpu::GpuBackend;
use yu_render::wgpu::WgpuRenderer;
use yu_save::NativeSaveFs;
use yu_save::SaveHost;
use yu_save::SaveState;
use yu_sound::SoundHost;
use yu_sound::SoundLoader;
use yu_sound::SoundState;
use yu_vfs::ChecksumPolicy;
use yu_vm::BootConfig;
use yu_vm::HostClock;
use yu_vm::Vm;
pub use yu_vm::event::MovieBackend;
pub use yu_vm::event::MovieHostFactory;
use yu_vm::input::InputFrame;
use yu_vm::input::InputTimeline;

use crate::CliResult;
use crate::Failure;
use crate::host_paths::HostPathOverrides;
use crate::host_paths::PlatformHome as HostPlatformHome;
use crate::project::CODEC;
use crate::project::Project;

const SOUND_DIAG_CAP: usize = 8192;

pub use yu_format::save::yssd::BlockCodec;

const SUBTITLE_KEY: &[u8] = b":subtitle/current";

pub fn tests_support_temp_root(tag: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/tmp")
        .join(tag)
}
