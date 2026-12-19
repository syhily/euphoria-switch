use yu_diag::Diag;

use crate::core::texture::AssetIssue;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SkippedOp {
    pub kind: &'static str,

    pub reason: String,

    pub detail: String,

    pub target: String,

    pub count: u32,
}

#[cfg(any(feature = "backend-soft", feature = "backend-wgpu"))]
pub(crate) fn code_diag(code: &'static str) -> Diag {
    Diag::recoverable(code, yu_diag::Boundary::Domain)
}

#[cfg(feature = "backend-wgpu")]
pub(crate) fn detail_diag(code: &'static str, detail: impl Into<String>) -> Diag {
    Diag::recoverable(code, yu_diag::Boundary::Domain).with_detail(detail)
}

#[cfg(any(feature = "backend-soft", feature = "backend-wgpu"))]
pub(crate) trait IntoSkip {
    fn into_skip(self) -> (String, String, Option<Diag>);
}

#[cfg(any(feature = "backend-soft", feature = "backend-wgpu"))]
impl IntoSkip for Diag {
    fn into_skip(self) -> (String, String, Option<Diag>) {
        (self.code.to_string(), self.detail.clone(), Some(self))
    }
}

#[cfg(any(feature = "backend-soft", feature = "backend-wgpu"))]
impl IntoSkip for &Diag {
    fn into_skip(self) -> (String, String, Option<Diag>) {
        (self.code.to_string(), self.detail.clone(), Some(self.clone()))
    }
}

#[cfg(any(feature = "backend-soft", feature = "backend-wgpu"))]
impl IntoSkip for &str {
    fn into_skip(self) -> (String, String, Option<Diag>) {
        (self.to_string(), String::new(), None)
    }
}

#[cfg(any(feature = "backend-soft", feature = "backend-wgpu"))]
impl IntoSkip for String {
    fn into_skip(self) -> (String, String, Option<Diag>) {
        (self, String::new(), None)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderPhases {
    pub plan_us: u64,

    pub snap_us: u64,

    pub image_us: u64,

    pub text_us: u64,

    pub copy_text_us: u64,

    pub rest_us: u64,

    pub encode_us: u64,

    pub submit_us: u64,
    pub readback_us: u64,
    pub asset_upload_us: u64,
    pub image_ops: u64,
    pub copy_ops: u64,
    pub apply_copy_us: Option<u64>,

    pub tail_us: u64,

    pub text_bake_us: u64,

    pub text_hash_us: u64,

    pub text_paint_us: u64,

    pub text_base_us: u64,

    pub text_cpu_base_us: u64,

    pub text_cpu_readback_us: u64,
    pub text_cpu_readbacks: u64,

    pub text_cpu_asset_us: u64,
    pub text_cpu_asset_bytes: u64,

    pub text_cpu_cached: u64,
    pub text_cpu_stores: u64,

    pub text_gpu_layers: u64,
    pub text_gpu_glyphs: u64,
    pub text_gpu_draws: u64,
    pub text_gpu_cached: u64,
    pub text_gpu_fallback: u64,

    pub image_paint_us: u64,

    pub image_pixel_us: u64,

    pub image_composite_us: u64,

    pub uploads: u64,

    pub upload_bytes: u64,

    pub upload_asset_bytes: u64,

    pub draw_calls: u64,

    pub readback_bytes: u64,

    pub copy_bytes: u64,

    pub copy_count: u64,

    pub snapshot_alloc: u64,

    pub decode_us: u64,
    pub decode_bytes: u64,

    pub image_merge_ops: u64,
    pub image_merge2_ops: u64,
    pub image_transition_ops: u64,
    pub image_bitwise_ops: u64,
    pub image_paint_ops: u64,
    pub image_pixel_ops: u64,
    pub image_sampled_ops: u64,

    pub memo_chains: u64,
    pub memo_hits: u64,

    pub surface_passes: u64,

    pub blits: u64,

    pub alias_hits: u64,

    pub reused_layers: u64,

    pub materialized: u64,

    pub cpu_fallbacks: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderReport {
    pub frame: u64,
    pub viewport_width: u32,
    pub viewport_height: u32,

    pub layers: usize,

    pub active_layers: usize,
    pub visible_layers: usize,

    pub passes: usize,

    pub offscreen_passes: usize,
    pub ops_total: usize,

    pub ops_drawn: usize,
    pub skipped_ops_total: u32,
    pub skipped: Vec<SkippedOp>,

    pub failed_targets: Vec<Vec<u8>>,

    pub missing_assets: Vec<AssetIssue>,

    pub skipped_text: usize,

    pub text_draws: usize,

    pub text_glyphs: usize,

    pub text_missing: usize,

    pub text_diags: Vec<String>,

    pub diags: Vec<Diag>,
    pub filter_mag: &'static str,
    pub filter_min: &'static str,
    pub filter_mip: &'static str,

    pub filter_source: &'static str,
    pub color_space: &'static str,
}
