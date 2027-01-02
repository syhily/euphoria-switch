use rustc_hash::FxHashMap;
use rustc_hash::FxHashSet;
use yu_gfx::ImageFormat;
use yu_vfs::DataSource;

use crate::core::texture::AssetIssue;
use crate::core::texture::CacheKey;
use crate::core::texture::Entry;
use crate::core::texture::MovieSlot;
use crate::core::texture::PrefetchWorker;
use crate::core::texture::Prefetched;
use crate::core::texture::Residency;
use crate::core::texture::Texture;
use crate::core::tuning::RenderTuning;

pub struct TextureStore {
    pub(super) source: std::sync::Arc<dyn DataSource>,
    pub(super) probe_order: Vec<ImageFormat>,
    pub(super) cache: FxHashMap<CacheKey, Entry>,
    pub(super) resident_assets: yu_gfx::ResidentAssets,
    pub(super) issues: FxHashMap<(Vec<u8>, std::borrow::Cow<'static, str>), std::rc::Rc<AssetIssue>>,
    pub(super) solid: Texture,
    pub(super) decoded: u64,
    pub(super) budget_bytes: usize,
    pub(super) resident_bytes: usize,
    pub(super) clock: u64,
    pub(super) failed_entries: usize,
    pub(super) frame_load_attempts: FxHashSet<CacheKey>,
    pub(super) fresh: FxHashSet<CacheKey>,
    pub(super) evicted_keys: Vec<Vec<u8>>,
    pub(super) budget_warned: bool,
    pub(super) movie_keeper: FxHashMap<Vec<u8>, u32>,
    pub(super) movies: FxHashMap<Vec<u8>, MovieSlot>,
    pub prefetch: Option<PrefetchWorker>,
    pub(super) preload_pool: Option<crate::core::texture::preload::PreloadWorkerPool>,
    pub(super) pending_preloads: FxHashMap<u64, (Vec<u8>, Vec<u8>, yu_vfs::LookupKey)>,
    pub(super) tuning: RenderTuning,
    pub(super) prefetch_pool: FxHashMap<Vec<u8>, Prefetched>,
    pub(super) prefetch_bytes: usize,
    pub(super) prefetch_budget_bytes: usize,
    pub(super) prefetch_in_flight_reserve: usize,
    pub(super) prefetch_clock: u64,
    pub(super) prefetch_hits: u64,
    pub(super) prefetch_dropped: u64,
    pub(super) prefetch_errors: u64,

    pub(super) prefetch_yielded: u64,

    pub(super) residency: Residency,
}

impl TextureStore {
    pub fn new(source: Box<dyn DataSource>, probe_order: Vec<ImageFormat>) -> Self {
        Self::new_with_tuning(source, probe_order, RenderTuning::default())
    }
    pub fn new_with_tuning(source: Box<dyn DataSource>, probe_order: Vec<ImageFormat>, tuning: RenderTuning) -> Self {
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
        let preload_pool = if cfg!(target_os = "horizon") && tuning.prefetch {
            crate::core::texture::preload::PreloadWorkerPool::spawn(std::sync::Arc::clone(&source), tuning).ok()
        } else {
            None
        };
        Self {
            source,
            probe_order,
            cache: FxHashMap::default(),
            resident_assets: Default::default(),
            issues: FxHashMap::default(),
            solid: Texture::solid_black_1x1(),
            decoded: 0,
            budget_bytes: tuning.asset_cache_mb.saturating_mul(1024 * 1024),
            resident_bytes: 0,
            clock: 0,
            failed_entries: 0,
            frame_load_attempts: FxHashSet::default(),
            fresh: FxHashSet::default(),
            evicted_keys: Vec::new(),
            budget_warned: false,
            movie_keeper: FxHashMap::default(),
            movies: FxHashMap::default(),
            prefetch,
            preload_pool,
            pending_preloads: FxHashMap::default(),
            tuning,
            prefetch_pool: FxHashMap::default(),
            prefetch_bytes: 0,
            prefetch_budget_bytes: tuning.prefetch_mb.saturating_mul(1024 * 1024),
            prefetch_in_flight_reserve: crate::core::texture::PREFETCH_IN_FLIGHT_RESERVE_BYTES,
            prefetch_clock: 0,
            prefetch_hits: 0,
            prefetch_dropped: 0,
            prefetch_errors: 0,
            prefetch_yielded: 0,
            residency: Residency::default(),
        }
    }
}
