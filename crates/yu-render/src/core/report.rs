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
pub(crate) struct SkipReason {
    pub(crate) code: String,
    pub(crate) detail: String,
    pub(crate) diag: Option<Diag>,
}

#[cfg(any(feature = "backend-soft", feature = "backend-wgpu"))]
pub(crate) trait IntoSkip {
    fn into_skip(self) -> SkipReason;
}

#[cfg(any(feature = "backend-soft", feature = "backend-wgpu"))]
impl IntoSkip for Diag {
    fn into_skip(self) -> SkipReason {
        SkipReason {
            code: self.code.to_string(),
            detail: self.detail.clone(),
            diag: Some(self),
        }
    }
}

#[cfg(any(feature = "backend-soft", feature = "backend-wgpu"))]
impl IntoSkip for &Diag {
    fn into_skip(self) -> SkipReason {
        SkipReason {
            code: self.code.to_string(),
            detail: self.detail.clone(),
            diag: Some(self.clone()),
        }
    }
}

#[cfg(any(feature = "backend-soft", feature = "backend-wgpu"))]
impl IntoSkip for &str {
    fn into_skip(self) -> SkipReason {
        SkipReason {
            code: self.to_string(),
            detail: String::new(),
            diag: None,
        }
    }
}

#[cfg(any(feature = "backend-soft", feature = "backend-wgpu"))]
impl IntoSkip for String {
    fn into_skip(self) -> SkipReason {
        SkipReason {
            code: self,
            detail: String::new(),
            diag: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderTiming {
    pub plan_us: u64,
    pub image_us: u64,
    pub text_us: u64,
    pub encode_us: u64,
    pub submit_us: u64,
    pub readback_us: u64,
    pub asset_upload_us: u64,
    pub apply_copy_us: Option<u64>,
    pub tail_us: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextRenderPhases {
    pub cpu_readback_us: u64,
    pub cpu_readbacks: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderTransfer {
    pub uploads: u64,
    pub upload_bytes: u64,
    pub upload_asset_bytes: u64,
    pub readback_bytes: u64,
    pub copy_bytes: u64,
    pub decode_us: u64,
    pub decode_bytes: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderPhases {
    pub timing: RenderTiming,
    pub text: TextRenderPhases,
    pub transfer: RenderTransfer,
    pub image_ops: u64,
    pub copy_ops: u64,
    pub draw_calls: u64,
    pub copy_count: u64,
    pub snapshot_alloc: u64,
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

#[cfg(any(feature = "backend-soft", feature = "backend-wgpu"))]
pub(crate) fn status_reason(op: &yu_gfx::Op) -> Option<&'static str> {
    match op.status() {
        yu_gfx::OpStatus::Executable => None,
        yu_gfx::OpStatus::Unimplemented(why) => Some(why),
    }
}

#[cfg(any(feature = "backend-soft", feature = "backend-wgpu"))]
pub(crate) fn op_kind(op: &yu_gfx::Op) -> &'static str {
    match op {
        yu_gfx::Op::Layer(_) => "layer",
        yu_gfx::Op::Group(_) => "group",
        yu_gfx::Op::Transition(_) => "transition",
        yu_gfx::Op::Mask(_) => "mask",
        yu_gfx::Op::Copy(_) => "copy",
        yu_gfx::Op::Image(_) => "image",
    }
}

#[cfg(any(feature = "backend-soft", feature = "backend-wgpu"))]
pub(crate) fn op_target(op: &yu_gfx::Op) -> String {
    match op {
        yu_gfx::Op::Layer(layer) => layer.id.display(),
        yu_gfx::Op::Group(group) => group.layer.id.display(),
        yu_gfx::Op::Transition(transition) => transition.layer.id.display(),
        yu_gfx::Op::Mask(mask) => mask.layer.id.display(),
        yu_gfx::Op::Copy(copy) => copy.dest.display(),
        yu_gfx::Op::Image(image) => image.target.as_ref().unwrap_or(&image.source).display(),
    }
}

#[cfg(any(feature = "backend-soft", feature = "backend-wgpu"))]
pub(crate) fn texture_target_bytes(op: &yu_gfx::Op) -> Option<&[u8]> {
    match op {
        yu_gfx::Op::Copy(copy) => Some(copy.dest.as_bytes()),
        yu_gfx::Op::Image(image) => Some(image.target.as_ref().unwrap_or(&image.source).as_bytes()),
        _ => None,
    }
}
