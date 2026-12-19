mod layer;
pub use layer::FileType;
pub use layer::Layer;
pub use layer::QueryField;

mod prewarm;
pub use load_file::LoadOutcome;
pub use loading::SoundCommand;
pub use prewarm::PrewarmedStream;
pub use query::SoundMeta;
pub use query::SoundSnapshot;

mod advance;
mod diagnostics;
mod load_file;
mod loading;
mod movie_audio;
mod prefetch;
mod query;

use std::collections::BTreeMap;
use std::sync::Arc;

use yu_diag::Diag;

use crate::decode::Pcm;
use crate::loader::SoundLoader;
use crate::stream::LEAD_MS;
use crate::stream::Stream;
use crate::stream::StreamCounters;

pub struct SoundState {
    pub(super) layers: BTreeMap<Vec<u8>, Layer>,
    pub(super) loader: Box<dyn SoundLoader>,

    pub(super) prewarmed_streams: BTreeMap<Vec<u8>, Stream>,
    pub(super) prewarm_hits: u64,

    pub(super) pcm_cache: BTreeMap<Vec<u8>, std::sync::Arc<Pcm>>,
    pub(super) pcm_cache_bytes: usize,

    pub(super) resolve_cache: BTreeMap<Vec<u8>, Option<Vec<u8>>>,

    pub(super) resolve_cache_hits: u64,

    pub(super) pcm_cache_hits: u64,
    pub(super) clock_ms: i64,

    pub(super) external_clock: bool,
    pub(super) async_decode: bool,
    pub(super) diags: Vec<Diag>,
    pub(super) frame: u64,

    pub(super) stream_counters: Arc<StreamCounters>,

    pub(crate) clipped_samples: std::sync::atomic::AtomicU64,

    pub(crate) rt_silence_samples: std::sync::atomic::AtomicU64,

    pub(crate) rt_miss_samples: std::sync::atomic::AtomicU64,

    pub(crate) movie: std::cell::RefCell<crate::movie::MovieAudio>,

    pub(crate) debug_capture: std::sync::Mutex<Option<Vec<f32>>>,

    pub(crate) capture_active: std::sync::atomic::AtomicBool,

    pub(super) full_decodes: u64,

    pub(super) tick_decode_us: u64,

    pub(super) probe_opus: bool,
}

impl SoundState {
    pub fn lock(mutex: &std::sync::Mutex<Self>) -> std::sync::MutexGuard<'_, Self> {
        mutex.lock().unwrap_or_else(|poisoned| {
            static LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                log::warn!(target: "yu-sound", "sound state mutex was poisoned; recovering state");
            }
            poisoned.into_inner()
        })
    }

    pub fn new(loader: Box<dyn SoundLoader>) -> Self {
        let mut layers = BTreeMap::new();
        layers.insert(crate::path::SOUND_ROOT.to_vec(), Layer::container());
        Self {
            layers,
            loader,
            prewarmed_streams: BTreeMap::new(),
            prewarm_hits: 0,
            pcm_cache: BTreeMap::new(),
            pcm_cache_bytes: 0,
            resolve_cache: BTreeMap::new(),
            resolve_cache_hits: 0,
            pcm_cache_hits: 0,
            clock_ms: 0,
            external_clock: false,
            async_decode: false,
            diags: Vec::new(),
            frame: 0,
            stream_counters: Arc::new(StreamCounters::default()),
            debug_capture: std::sync::Mutex::new(None),
            capture_active: std::sync::atomic::AtomicBool::new(false),
            clipped_samples: std::sync::atomic::AtomicU64::new(0),
            rt_silence_samples: std::sync::atomic::AtomicU64::new(0),
            rt_miss_samples: std::sync::atomic::AtomicU64::new(0),
            movie: std::cell::RefCell::new(crate::movie::MovieAudio::new()),
            full_decodes: 0,
            tick_decode_us: 0,
            probe_opus: false,
        }
    }
    pub fn set_probe_opus(&mut self, on: bool) {
        self.probe_opus = on;
        if !on {
            self.resolve_cache.clear();
        }
    }
    pub fn layers_len(&self) -> usize {
        self.layers.len()
    }
    pub fn layer(&self, id: &[u8]) -> Option<&Layer> {
        let key = crate::path::normalize(id)?.key;
        self.layers.get(&key)
    }
    pub(crate) fn layers_iter(&self) -> impl Iterator<Item = (&Vec<u8>, &Layer)> {
        self.layers.iter()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayState {
    Stopped = 0,
    Loaded = 1,
    Playing = 2,
    Steady = 3,
    FadingOut = 4,
}

impl PlayState {
    pub const fn audible(self) -> bool {
        matches!(self, PlayState::Playing | PlayState::Steady | PlayState::FadingOut)
    }
}

#[derive(Clone, Debug)]
pub struct Fade {
    active: bool,
    start_ms: i64,
    duration_ms: i64,
    from: i64,
    to: i64,
}

impl Fade {
    const fn none() -> Self {
        Self {
            active: false,
            start_ms: 0,
            duration_ms: 0,
            from: 0,
            to: 0,
        }
    }
}

pub const QUERY_FIELDS_IN_ORDER: [QueryField; 22] = [
    QueryField::Exist,
    QueryField::E,
    QueryField::Play,
    QueryField::Pause,
    QueryField::Volume,
    QueryField::Pan,
    QueryField::Pitch,
    QueryField::FileType,
    QueryField::File,
    QueryField::Start,
    QueryField::Restart,
    QueryField::End,
    QueryField::Loop,
    QueryField::LoopCount,
    QueryField::Time,
    QueryField::TotalTime,
    QueryField::Channel,
    QueryField::Bit,
    QueryField::Sampling,
    QueryField::DataLeft,
    QueryField::DataRight,
    QueryField::Codec,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DecodeStats {
    pub full_decodes: u64,

    pub decode_us: u64,

    pub tick_decode_us: u64,

    pub decoded_frames: u64,

    pub seeks: u64,
    pub seek_us: u64,

    pub slow_seeks: u64,

    pub underruns: u64,

    pub decode_errors: u64,
}

const DIAG_CAP: usize = 4096;

const PCM_CACHE_CAP: usize = 96 * 1024 * 1024;

const RESOLVE_CACHE_CAP: usize = 4096;

const PREWARMED_STREAM_CAP: usize = 8;

fn reset_for_load(layer: &mut Layer) {
    layer.pan = 256;
    layer.pitch = 256;
    layer.start_ms = 0;
    layer.restart_ms = 0;
    layer.end_ms = 0;
    layer.set_position(0);
    layer.delay_ms = 0.0;
    layer.fade = Fade::none();
}

fn prefetch_stream(layer: &Layer, position_ms: i64) -> u64 {
    let started = std::time::Instant::now();
    if let Some(stream) = layer.stream.borrow_mut().as_mut() {
        stream.prefetch(position_ms, LEAD_MS);
    }
    u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX)
}

fn display(bytes: &[u8]) -> String {
    let mut s = String::new();
    for &b in bytes {
        if (0x20..0x7f).contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("\\x{b:02x}"));
        }
    }
    s
}

impl SoundState {
    pub fn set_external_clock(&mut self, on: bool) {
        self.external_clock = on;
    }

    pub fn external_clock(&self) -> bool {
        self.external_clock
    }

    pub fn set_async_decode(&mut self, on: bool) {
        self.async_decode = on;
    }

    pub fn async_decode(&self) -> bool {
        self.async_decode
    }
}
