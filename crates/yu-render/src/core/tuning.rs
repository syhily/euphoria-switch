#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderTuning {
    pub prefetch: bool,
    pub prefetch_mb: usize,
    pub prefetch_window: usize,
    pub asset_cache_mb: usize,
    pub asset_name_fallback: bool,
    pub snapshot_defer: bool,
    pub text_base_cache: bool,
    pub text_gpu: bool,
    pub exact_compute: bool,
    pub font_fallback: bool,
    pub pipeline_prewarm: bool,
    pub warm_upload_budget_us: u64,
    pub warm_upload_max_bytes: usize,
}

impl Default for RenderTuning {
    fn default() -> Self {
        Self {
            prefetch: false,
            prefetch_mb: 128,
            prefetch_window: 2048,
            asset_cache_mb: 512,
            asset_name_fallback: true,
            snapshot_defer: false,
            text_base_cache: true,
            text_gpu: true,
            exact_compute: true,
            font_fallback: false,
            pipeline_prewarm: true,
            warm_upload_budget_us: 2_000,
            warm_upload_max_bytes: usize::MAX,
        }
    }
}
