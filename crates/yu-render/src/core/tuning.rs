#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderTuning {
    pub prefetch: bool,
    pub prefetch_mb: usize,
    pub prefetch_window: usize,
    pub asset_cache_mb: usize,
    pub exact_compute: bool,
    pub exact_carry_relaxed: bool,
    pub raster_simple_layers: bool,
    pub screen_prefix_reuse: bool,
    pub glyph_prefetch_workers: usize,
    pub glyph_cache_mp: u32,
    pub font_fallback: bool,
    pub pipeline_prewarm: bool,
    pub warm_upload_budget_us: u64,
    pub warm_upload_max_bytes: usize,
}

impl Default for RenderTuning {
    fn default() -> Self {
        Self {
            prefetch: false,
            // yu_host::create::HOST_PREFETCH_MB / HOST_ASSET_CACHE_MB carry the soak evidence; hosts set
            // both explicitly, these are the crate defaults for tooling.
            prefetch_mb: 32,
            prefetch_window: 2048,
            asset_cache_mb: 32,
            exact_compute: true,
            exact_carry_relaxed: false,
            raster_simple_layers: false,
            screen_prefix_reuse: false,
            glyph_prefetch_workers: 0,
            glyph_cache_mp: 8,
            font_fallback: false,
            pipeline_prewarm: true,
            warm_upload_budget_us: 2_000,
            warm_upload_max_bytes: usize::MAX,
        }
    }
}
