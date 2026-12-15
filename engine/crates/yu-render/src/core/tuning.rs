#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PngBackend {
    Image,

    Libpng,
}

impl PngBackend {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "" | "image" | "stb" => Ok(Self::Image),
            "libpng" => Ok(Self::Libpng),
            other => Err(format!(
                "png_backend accepts only image|libpng, got `{other}`"
            )),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Libpng => "libpng",
        }
    }
}

impl Default for PngBackend {
    fn default() -> Self {
        Self::Image
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderTuning {
    pub prefetch: bool,

    pub prefetch_mb: usize,

    pub prefetch_window: usize,

    pub asset_cache_mb: usize,

    pub asset_name_fallback: bool,

    pub bilinear_scale: bool,

    pub snapshot_defer: bool,

    pub text_base_cache: bool,

    pub text_gpu: bool,

    pub font_fallback: bool,

    pub pipeline_prewarm: bool,

    pub warm_upload_budget_us: u64,

    pub warm_upload_max_bytes: usize,

    pub png_backend: PngBackend,

    pub asset_timing: bool,

    pub tick_split: bool,

    pub cg_timing: bool,

    pub readback_debug: bool,

    pub trans_debug: bool,

    pub text_gpu_debug: bool,

    pub render_timing: bool,

    pub render_trace_geometry: bool,

    pub p8_timing: bool,

    pub font_trace: bool,

    pub png_cmp: bool,

    pub vm_profile: bool,
}

impl Default for RenderTuning {
    fn default() -> Self {
        Self {
            prefetch: false,
            prefetch_mb: 128,
            prefetch_window: 2048,
            asset_cache_mb: 512,
            asset_name_fallback: true,
            bilinear_scale: false,
            snapshot_defer: false,
            text_base_cache: true,
            text_gpu: true,
            font_fallback: false,
            pipeline_prewarm: true,
            warm_upload_budget_us: 2_000,
            warm_upload_max_bytes: usize::MAX,
            png_backend: PngBackend::Image,
            asset_timing: false,
            tick_split: false,
            cg_timing: false,
            readback_debug: false,
            trans_debug: false,
            text_gpu_debug: false,
            render_timing: false,
            render_trace_geometry: false,
            p8_timing: false,
            font_trace: false,
            png_cmp: false,
            vm_profile: false,
        }
    }
}
