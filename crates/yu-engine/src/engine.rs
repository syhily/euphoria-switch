mod engine_group;
pub use engine_group::Engine;
mod graphics_host;

mod options;
pub use options::{
    connect_command_text, frame_total_to_diag, text_paint, AudioOut, Backend, CompatMode,
    DiagReport, EngineOptions, FontChoice, FrameOpSummary, FrameReport, Lifecycle, RenderedFrame,
    WaitingTask,
};
use options::{FrameDiagTotal, MovieAudioDelta, Probe, Renderer};
mod clock;
pub use clock::RealtimeClock;
mod sound;
use sound::VfsSoundLoader;
mod font;
pub use font::apply_patch_font;
mod trace;
pub use trace::vm_store_text;
use trace::{dump_frame_surface, frame_digest_env, write_frame_digest, TraceHost, TraceSink};
mod boot;
use boot::{average, boot, compare_reports, device_options, push_history, BootBundle};
pub use boot::{detect_save_container_version, first_version_cmp};
mod input;
pub use input::{expire_input_pulses, write_input_timeline};
mod lifecycle;
mod movie;
mod report;
mod screen;
mod tick;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use crate::host_paths::{HostPathOverrides, PlatformHome as HostPlatformHome};
use yu_gfx::{
    json, probe_order_from_codes, probe_order_from_codes_v500, CompositorFrame, GfxConfig, GfxHost,
    GfxState, Op, PassTarget, SizeU32, TextureRef, TextureSampler, Viewport,
};
use yu_render::core::{png, RenderPhases, RenderReport, Surface, TextureStore};
use yu_render::soft::{frame_has_drawable_output, SoftRenderer};
use yu_render::wgpu::{DeviceOptions, GpuBackend, WgpuRenderer};
use yu_rt::input::{InputFrame, InputTimeline};
use yu_rt::{BootConfig, HostClock, Vm};
use yu_save::{NativeSaveFs, SaveHost, SaveState};
use yu_sound::{SoundHost, SoundLoader, SoundState};

use crate::project::{Project, CODEC};
use crate::{CliResult, Failure};
use yu_vfs::ChecksumPolicy;

pub use yu_rt::event::{MovieBackend, MovieHostFactory};

const SOUND_DIAG_CAP: usize = 8192;

pub use yu_format::yssd::BlockCodec;

const SUBTITLE_KEY: &[u8] = b":subtitle/current";

pub fn tests_support_temp_root(tag: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/tmp")
        .join(tag)
}
