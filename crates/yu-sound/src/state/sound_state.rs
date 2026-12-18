use super::*;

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
