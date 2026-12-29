use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::rc::Rc;

use yu_gfx::CompositorFrame;
use yu_gfx::LayerId;
use yu_gfx::Op;
use yu_gfx::TextureRef;
use yu_render::core::RenderReport;
use yu_render::core::SkippedOp;
use yu_render::core::Surface;
use yu_render::core::test_support::SkipInput;

use crate::soft::render::op_kind;
use crate::soft::render::op_target;
use crate::soft::render::texture_target_bytes;
use crate::soft::text::TextComposer;
use crate::soft::texture::Texture;

pub(crate) struct RenderState<'a> {
    pub(crate) offscreens: BTreeMap<LayerId, std::sync::Arc<Surface>>,
    pub(crate) diffusion_seed: &'a mut u32,
    pub(crate) texture_overrides: BTreeMap<LayerId, Rc<Texture>>,
    pub(crate) override_bases: BTreeMap<LayerId, TextureRef>,
    pub(crate) text_override_ids: BTreeSet<LayerId>,
    pub(crate) text_composed: BTreeSet<LayerId>,
    pub(crate) skipped: BTreeMap<(&'static str, String, String, String), u32>,
    pub(crate) failed_targets: BTreeSet<Vec<u8>>,
    pub(crate) report: RenderReport,
    pub(crate) text: &'a mut TextComposer,
    pub(crate) override_hash_memo: &'a mut std::collections::HashMap<usize, (std::rc::Weak<Texture>, u64)>,
}

impl<'a> RenderState<'a> {
    pub(crate) fn new(
        frame: &CompositorFrame,
        text: &'a mut TextComposer,
        diffusion_seed: &'a mut u32,
        override_hash_memo: &'a mut std::collections::HashMap<usize, (std::rc::Weak<Texture>, u64)>,
    ) -> Self {
        let visible_layers = frame.layers.iter().filter(|l| l.visible).count();
        Self {
            offscreens: BTreeMap::new(),
            diffusion_seed,
            texture_overrides: BTreeMap::new(),
            override_bases: BTreeMap::new(),
            text_override_ids: BTreeSet::new(),
            text_composed: BTreeSet::new(),
            skipped: BTreeMap::new(),
            failed_targets: BTreeSet::new(),
            text,
            override_hash_memo,
            report: RenderReport {
                frame: frame.frame,
                viewport_width: frame.viewport.width,
                viewport_height: frame.viewport.height,
                layers: frame.layers.len(),

                active_layers: frame.layers.len(),
                visible_layers,
                passes: 0,
                offscreen_passes: 0,
                ops_total: 0,
                ops_drawn: 0,
                skipped_ops_total: 0,
                skipped: Vec::new(),
                failed_targets: Vec::new(),
                missing_assets: Vec::new(),
                skipped_text: frame.text.iter().filter(|t| t.flags.is_none()).count(),
                text_draws: 0,
                text_glyphs: 0,
                text_missing: 0,
                text_diags: Vec::new(),
                diags: Vec::new(),
                filter_mag: frame.filter.mag.as_str(),
                filter_min: frame.filter.min.as_str(),
                filter_mip: frame.filter.mip.as_str(),
                filter_source: frame.filter.source.as_str(),
                color_space: frame.color_space.as_str(),
            },
        }
    }

    pub(crate) fn memo_texture_hash(&mut self, texture: &Rc<Texture>) -> u64 {
        let key = Rc::as_ptr(texture) as usize;
        if let Some((weak, hash)) = self.override_hash_memo.get(&key)
            && weak.upgrade().is_some_and(|live| Rc::ptr_eq(&live, texture))
        {
            return *hash;
        }
        let hash = yu_render::core::text::texture_content_hash(texture);
        if self.override_hash_memo.len() > 4096 {
            self.override_hash_memo.retain(|_, (weak, _)| weak.strong_count() > 0);
        }
        self.override_hash_memo.insert(key, (Rc::downgrade(texture), hash));
        hash
    }

    pub(crate) fn skip_op(&mut self, op: &Op, reason: impl SkipInput) {
        self.report.skipped_ops_total += 1;
        if let Some(target) = texture_target_bytes(op) {
            self.failed_targets.insert(target.to_vec());
        }
        let yu_render::core::test_support::SkipParts { code, detail, diag } = reason.into_skip_parts();
        if let Some(diag) = diag {
            self.report.diags.push(diag);
        }
        let key = (op_kind(op), code, detail, op_target(op));
        *self.skipped.entry(key).or_insert(0) += 1;
    }

    pub(crate) fn finish(mut self) -> RenderReport {
        self.report.skipped = self
            .skipped
            .into_iter()
            .map(|((kind, reason, detail, target), count)| SkippedOp {
                kind,
                reason,
                detail,
                target,
                count,
            })
            .collect();
        self.report.failed_targets = self.failed_targets.into_iter().collect();
        self.report
    }
}
