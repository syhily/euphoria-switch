mod baked;
mod build;
mod collect;
mod emit;
mod group;
mod layer;
mod order;
mod projection;
mod readers;
mod texture_ops;
mod transition;
pub(in crate::state) mod tree;

use std::rc::Rc;
use std::sync::Arc;

use crate::SizeU32;
use crate::layer::CopyId;
use crate::layer::Layer;
use crate::layer::LayerId;
use crate::layer::TextureRef;
use crate::op::Op;
use crate::state::GfxState;
use crate::text::TextDraw;
use crate::text::TextLayoutFrame;
use crate::transition::MaskTransform;

impl GfxState {
    pub(crate) fn image_pending(&self, id: &LayerId) -> bool {
        self.image_target_counts.contains_key(id) || self.baked_images.borrow().contains_key(id)
    }

    pub(crate) fn text_pending(&self, id: &LayerId) -> bool {
        self.text_draws.get(id).is_some_and(|t| !t.draws.is_empty())
            || self.text_surface.layer.as_ref() == Some(id) && !self.text_surface.glyphs.is_empty()
    }

    pub(crate) fn surface_has_pending_draws(&self, id: &LayerId) -> bool {
        self.image_pending(id) || self.text_pending(id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FastCg {
    Miss,
    NoOp,
    Changed,
}

#[derive(Default)]
pub struct ProbeCache<'a> {
    pub(super) visible: rustc_hash::FxHashMap<&'a LayerId, bool>,
    pub(super) mask_base: rustc_hash::FxHashMap<&'a LayerId, Option<TextureRef>>,
    pub(super) mask_transform: rustc_hash::FxHashMap<&'a LayerId, MaskTransform>,
}

pub trait TextureSampler {
    fn size(&mut self, texture: &TextureRef) -> Option<SizeU32>;

    fn sample(&mut self, texture: &TextureRef, x: i64, y: i64) -> Option<[u8; 4]>;
}

#[derive(Default)]
struct FrameParts<'a> {
    probe: ProbeCache<'a>,
    needed_snapshots: rustc_hash::FxHashSet<CopyId>,
    snapshot_layers: rustc_hash::FxHashSet<&'a LayerId>,
    copy_overrides: rustc_hash::FxHashMap<LayerId, (CopyId, TextureRef)>,
    copy_reads: rustc_hash::FxHashSet<&'a LayerId>,
    needed_sources: rustc_hash::FxHashSet<&'a LayerId>,
    readers: rustc_hash::FxHashSet<&'a LayerId>,
    texture_ops: Vec<(u64, Op)>,
    active_ids: rustc_hash::FxHashSet<&'a LayerId>,
    text_layout: Option<TextLayoutFrame>,
    text_draws: Arc<[TextDraw]>,
    subtitle_layer: Option<Rc<Layer>>,
}
