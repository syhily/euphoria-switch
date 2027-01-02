mod advance;
mod diagnostics;
mod layer;
mod load_file;
mod loading;
mod prefetch;
mod query;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::Mutex;

pub use layer::FileType;
pub use layer::Layer;
pub use layer::QueryField;
pub use load_file::LoadOutcome;
pub use loading::SoundCommand;
pub use prefetch::PrewarmedStream;
pub use query::SoundMeta;
pub use query::SoundSnapshot;
use yu_diag::Diag;

use crate::SoundLoader;
use crate::decode::Pcm;
use crate::stream::LEAD_MS;
use crate::stream::Stream;

pub struct SoundState {
    pub(super) layers: BTreeMap<Vec<u8>, Layer>,
    pub(super) loader: Box<dyn SoundLoader>,
    pub(super) prewarmed_streams: BTreeMap<Vec<u8>, Arc<Mutex<Stream>>>,
    pub(super) prewarm_hits: u64,
    pub(super) pcm_cache: BTreeMap<Vec<u8>, std::sync::Arc<Pcm>>,
    pub(super) pcm_cache_bytes: usize,
    pub(super) pcm_cache_cap: usize,
    pub(super) pcm_cache_hits: u64,
    pub(super) pcm_decodes: u64,
    pub(super) resolve_cache: BTreeMap<Vec<u8>, Option<Vec<u8>>>,
    pub(super) resolve_cache_hits: u64,
    pub(super) clock_ms: i64,
    pub(super) external_clock: bool,
    pub(super) async_decode: bool,
    pub(super) diags: Vec<Diag>,
    pub(super) frame: u64,
    pub(crate) clipped_samples: std::sync::atomic::AtomicU64,
    pub(crate) rt_silence_samples: std::sync::atomic::AtomicU64,
    pub(crate) rt_miss_samples: std::sync::atomic::AtomicU64,
    pub(crate) movie: std::cell::RefCell<crate::movie::MovieAudio>,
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

    pub fn try_lock(mutex: &std::sync::Mutex<Self>) -> Option<std::sync::MutexGuard<'_, Self>> {
        match mutex.try_lock() {
            Ok(guard) => Some(guard),
            Err(std::sync::TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => None,
        }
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
            pcm_cache_cap: PCM_CACHE_CAP,
            pcm_cache_hits: 0,
            pcm_decodes: 0,
            resolve_cache: BTreeMap::new(),
            resolve_cache_hits: 0,
            clock_ms: 0,
            external_clock: false,
            async_decode: false,
            diags: Vec::new(),
            frame: 0,
            clipped_samples: std::sync::atomic::AtomicU64::new(0),
            rt_silence_samples: std::sync::atomic::AtomicU64::new(0),
            rt_miss_samples: std::sync::atomic::AtomicU64::new(0),
            movie: std::cell::RefCell::new(crate::movie::MovieAudio::new()),
            probe_opus: false,
        }
    }
    pub fn resident_bytes(&self) -> usize {
        let streams = self
            .layers
            .values()
            .filter_map(|layer| layer.stream.as_ref())
            .chain(self.prewarmed_streams.values())
            .filter_map(|shared| Stream::try_lock(shared))
            .map(|stream| stream.resident_bytes())
            .sum::<usize>();
        self.pcm_cache_bytes
            + streams
            + self.movie.borrow().resident_bytes()
            + self
                .resolve_cache
                .values()
                .map(|entry| entry.as_ref().map_or(0, Vec::len))
                .sum::<usize>()
    }

    pub fn pcm_stats(&self) -> PcmStats {
        PcmStats {
            bytes: self.pcm_cache_bytes,
            entries: self.pcm_cache.len(),
            hits: self.pcm_cache_hits,
            decodes: self.pcm_decodes,
            cap: self.pcm_cache_cap,
        }
    }

    pub fn set_pcm_cache_cap(&mut self, bytes: usize) {
        self.pcm_cache_cap = bytes;
        while self.pcm_cache_bytes > bytes {
            let Some((_, old)) = self.pcm_cache.pop_first() else {
                break;
            };
            self.pcm_cache_bytes = self
                .pcm_cache_bytes
                .saturating_sub(old.samples.len() * std::mem::size_of::<i16>());
        }
    }

    pub fn set_probe_opus(&mut self, on: bool) {
        self.probe_opus = on;
        if !on {
            self.resolve_cache.clear();
        }
    }

    pub fn layer(&self, id: &[u8]) -> Option<&Layer> {
        let key = crate::path::normalize(id)?.key;
        self.layers.get(&key)
    }
    pub(crate) fn layers_iter(&self) -> impl Iterator<Item = (&Vec<u8>, &Layer)> {
        self.layers.iter()
    }

    #[must_use]
    pub fn has_active_audio(&self) -> bool {
        self.layers
            .values()
            .any(|layer| (!layer.container || layer.has_stream()) && layer.state.audible() && !layer.paused)
            || self.movie.borrow().is_playing()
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

const DIAG_CAP: usize = 4096;
// target/macos-soak-evidence/l0-measure-3: zero whole-file PCM loads over the smoke tier (columns
// pcm_hits, pcm_decodes; every voice, SE and BGM is an Ogg stream), so nothing is resident here and the
// former 96 MiB cap bounded an empty cache.
const PCM_CACHE_CAP: usize = 0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PcmStats {
    pub bytes: usize,

    pub entries: usize,

    pub hits: u64,

    pub decodes: u64,

    pub cap: usize,
}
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

fn prefetch_stream(layer: &mut Layer, position_ms: i64) {
    let Some(shared) = layer.stream.as_ref().map(Arc::clone) else {
        return;
    };
    let mut stream = Stream::lock(&shared);
    layer.deliver_pending_seek(&mut stream);
    stream.prefetch(position_ms, LEAD_MS);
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
