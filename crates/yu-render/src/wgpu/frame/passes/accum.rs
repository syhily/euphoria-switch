use std::collections::BTreeMap;
use std::collections::BTreeSet;

use yu_gfx::CompositorFrame;
use yu_gfx::Op;

use crate::core::AssetIssue;
use crate::core::IntoSkip;
use crate::core::RenderReport;
use crate::core::SkippedOp;
use crate::wgpu::frame::passes::op_kind;
use crate::wgpu::frame::passes::op_target;
use crate::wgpu::frame::passes::texture_target_bytes;

pub(crate) struct Accum {
    pub(crate) frame: u64,
    pub(crate) viewport_width: u32,
    pub(crate) viewport_height: u32,
    pub(crate) layers: usize,
    pub(crate) active_layers: usize,
    pub(crate) visible_layers: usize,
    pub(crate) passes: usize,
    pub(crate) offscreen_passes: usize,
    pub(crate) ops_total: usize,
    pub(crate) ops_drawn: usize,
    pub(crate) skipped_ops_total: u32,
    pub(crate) skipped: BTreeMap<(&'static str, String, String, String), u32>,
    pub(crate) diags: Vec<yu_diag::Diag>,
    pub(crate) failed_targets: BTreeSet<Vec<u8>>,
    pub(crate) skipped_text: usize,
    pub(crate) text_draws: usize,
    pub(crate) text_glyphs: usize,
    pub(crate) text_missing: usize,
    pub(crate) text_diags: Vec<String>,
    pub(crate) filter_mag: &'static str,
    pub(crate) filter_min: &'static str,
    pub(crate) filter_mip: &'static str,
    pub(crate) filter_source: &'static str,
    pub(crate) color_space: &'static str,
}

impl Accum {
    pub(crate) fn new(frame: &CompositorFrame) -> Self {
        Self {
            frame: frame.frame,
            viewport_width: frame.viewport.width,
            viewport_height: frame.viewport.height,
            layers: frame.layers.len(),
            active_layers: frame.active_layers.as_ref().map_or(frame.layers.len(), Vec::len),
            visible_layers: frame.layers.iter().filter(|l| l.visible).count(),
            passes: 0,
            offscreen_passes: 0,
            ops_total: 0,
            ops_drawn: 0,
            skipped_ops_total: 0,
            skipped: BTreeMap::new(),
            diags: Vec::new(),
            failed_targets: BTreeSet::new(),
            skipped_text: frame.text.iter().filter(|t| t.flags.is_none()).count(),
            text_draws: 0,
            text_glyphs: 0,
            text_missing: 0,
            text_diags: Vec::new(),
            filter_mag: frame.filter.mag.as_str(),
            filter_min: frame.filter.min.as_str(),
            filter_mip: frame.filter.mip.as_str(),
            filter_source: frame.filter.source.as_str(),
            color_space: frame.color_space.as_str(),
        }
    }

    pub(crate) fn skip(&mut self, op: &Op, reason: impl IntoSkip) {
        self.skipped_ops_total += 1;
        if let Some(target) = texture_target_bytes(op) {
            self.failed_targets.insert(target.to_vec());
        }
        let crate::core::report::SkipReason { code, detail, diag } = reason.into_skip();
        if let Some(diag) = diag {
            self.diags.push(diag);
        }
        let key = (op_kind(op), code, detail, op_target(op));
        *self.skipped.entry(key).or_insert(0) += 1;
    }

    pub(crate) fn finish(self, missing_assets: Vec<AssetIssue>) -> RenderReport {
        debug_assert_eq!(
            self.ops_total,
            self.ops_drawn + self.skipped_ops_total as usize,
            "every op must be either drawn or skipped exactly once"
        );
        RenderReport {
            frame: self.frame,
            viewport_width: self.viewport_width,
            viewport_height: self.viewport_height,
            layers: self.layers,
            active_layers: self.active_layers,
            visible_layers: self.visible_layers,
            passes: self.passes,
            offscreen_passes: self.offscreen_passes,
            ops_total: self.ops_total,
            ops_drawn: self.ops_drawn,
            skipped_ops_total: self.skipped_ops_total,
            skipped: self
                .skipped
                .into_iter()
                .map(|((kind, reason, detail, target), count)| SkippedOp {
                    kind,
                    reason,
                    detail,
                    target,
                    count,
                })
                .collect(),
            failed_targets: self.failed_targets.into_iter().collect(),
            missing_assets,
            skipped_text: self.skipped_text,
            text_draws: self.text_draws,
            text_glyphs: self.text_glyphs,
            text_missing: self.text_missing,
            text_diags: self.text_diags,
            diags: self.diags,
            filter_mag: self.filter_mag,
            filter_min: self.filter_min,
            filter_mip: self.filter_mip,
            filter_source: self.filter_source,
            color_space: self.color_space,
        }
    }
}
