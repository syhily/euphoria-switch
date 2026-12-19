use rustc_hash::FxHashMap;
use rustc_hash::FxHashSet;
use yu_format::Codec;
use yu_gfx::ImageFormat;
use yu_vfs::DataSource;

use crate::core::texture::AssetIssue;
use crate::core::texture::CacheKey;
use crate::core::texture::Entry;
use crate::core::texture::MovieSlot;
use crate::core::texture::PrefetchWorker;
use crate::core::texture::Prefetched;
use crate::core::texture::Texture;
use crate::core::tuning::RenderTuning;

type TrimBounds = FxHashMap<Vec<u8>, FxHashMap<i64, Option<(u32, u32, u32, u32)>>>;
pub struct TextureStore {
    pub(super) source: std::sync::Arc<dyn DataSource>,
    pub(super) codec: Codec,
    pub(super) probe_order: Vec<ImageFormat>,
    pub(super) cache: FxHashMap<CacheKey, Entry>,
    pub(super) resident_assets: yu_gfx::ResidentAssets,

    pub(super) issues: FxHashMap<(Vec<u8>, std::borrow::Cow<'static, str>), std::rc::Rc<AssetIssue>>,
    pub(super) solid: Texture,
    pub(super) decoded: u64,

    pub(super) decode_us: u64,
    pub(super) decode_bytes: u64,

    pub(super) budget_bytes: usize,

    pub(super) resident_bytes: usize,

    pub(super) clock: u64,

    pub(super) failed_entries: usize,
    pub(super) frame_load_attempts: FxHashSet<CacheKey>,

    pub(super) trim_bounds: TrimBounds,
    pub(super) alpha_channel: FxHashSet<Vec<u8>>,

    pub(super) fresh: FxHashSet<CacheKey>,

    pub(super) evicted: u64,

    pub(super) evicted_keys: Vec<Vec<u8>>,

    pub(super) budget_warned: bool,

    pub(super) name_fallback: bool,

    pub(super) name_fallback_hits: u64,

    pub(super) movie_keeper: FxHashMap<Vec<u8>, u32>,

    pub(super) movies: FxHashMap<Vec<u8>, MovieSlot>,

    pub prefetch: Option<PrefetchWorker>,

    pub(super) tuning: RenderTuning,

    pub(super) prefetch_pool: FxHashMap<Vec<u8>, Prefetched>,
    pub(super) prefetch_bytes: usize,
    pub(super) prefetch_budget_bytes: usize,
    pub(super) prefetch_clock: u64,

    pub(super) prefetch_hits: u64,

    pub(super) prefetch_dropped: u64,

    pub(super) prefetch_errors: u64,
}

impl TextureStore {
    pub fn new(source: Box<dyn DataSource>, codec: Codec, probe_order: Vec<ImageFormat>) -> Self {
        Self::new_with_tuning(source, codec, probe_order, RenderTuning::default())
    }
    pub fn new_with_tuning(
        source: Box<dyn DataSource>,
        codec: Codec,
        probe_order: Vec<ImageFormat>,
        tuning: RenderTuning,
    ) -> Self {
        let source: std::sync::Arc<dyn DataSource> = std::sync::Arc::from(source);
        let prefetch = if tuning.prefetch {
            match Self::spawn_prefetch_worker(std::sync::Arc::clone(&source), tuning) {
                Ok(worker) => Some(worker),
                Err(err) => {
                    log::warn!(
                        target: "yu-render",
                        "[asset] prefetch worker failed to start; falling back to fully synchronous loading: {err}"
                    );
                    None
                }
            }
        } else {
            None
        };
        Self {
            source,
            codec,
            probe_order,
            cache: FxHashMap::default(),
            resident_assets: Default::default(),
            issues: FxHashMap::default(),
            solid: Texture::solid_black_1x1(),
            decoded: 0,
            decode_us: 0,
            decode_bytes: 0,
            budget_bytes: tuning.asset_cache_mb.saturating_mul(1024 * 1024),
            resident_bytes: 0,
            clock: 0,
            failed_entries: 0,
            frame_load_attempts: FxHashSet::default(),
            trim_bounds: FxHashMap::default(),
            alpha_channel: FxHashSet::default(),
            fresh: FxHashSet::default(),
            evicted: 0,
            evicted_keys: Vec::new(),
            budget_warned: false,
            name_fallback: tuning.asset_name_fallback,
            name_fallback_hits: 0,
            movie_keeper: FxHashMap::default(),
            movies: FxHashMap::default(),
            prefetch,
            tuning,
            prefetch_pool: FxHashMap::default(),
            prefetch_bytes: 0,
            prefetch_budget_bytes: tuning.prefetch_mb.saturating_mul(1024 * 1024),
            prefetch_clock: 0,
            prefetch_hits: 0,
            prefetch_dropped: 0,
            prefetch_errors: 0,
        }
    }
}
