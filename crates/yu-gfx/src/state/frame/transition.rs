use crate::layer::LayerId;
use crate::layer::TextureRef;
use crate::op::ImageAction;
use crate::op::OpStatus;
use crate::state::GfxState;
use crate::state::frame::ProbeCache;
use crate::transition::MaskTransform;

impl GfxState {
    pub(crate) fn transition_pair<'a>(&'a self, tid: &'a LayerId, cache: &mut ProbeCache<'a>) -> Option<TextureRef> {
        self.nodes.get(tid).and_then(|n| {
            if n.layer.is_group() {
                if self.group_has_visible_content(tid, cache) {
                    Some(TextureRef::Offscreen(tid.clone()))
                } else {
                    None
                }
            } else {
                Some(n.layer.texture.clone())
            }
        })
    }

    pub(crate) fn transition_mask_base<'a>(
        &'a self,
        tid: &'a LayerId,
        cache: &mut ProbeCache<'a>,
    ) -> Option<TextureRef> {
        if let Some(hit) = cache.mask_base.get(tid) {
            return hit.clone();
        }
        let result = self.transition_mask_base_uncached(tid);
        cache.mask_base.insert(tid, result.clone());
        result
    }

    pub(crate) fn transition_mask_base_uncached(&self, tid: &LayerId) -> Option<TextureRef> {
        let node = self.nodes.get(tid)?;
        if !matches!(node.layer.texture, TextureRef::None | TextureRef::SolidBlack1x1) {
            return Some(node.layer.texture.clone());
        }
        self.image_log.iter().rev().find_map(|op| {
            if op.target.as_ref() != Some(tid) || op.status != OpStatus::Executable {
                return None;
            }
            if !matches!(op.action, ImageAction::SizeNearest | ImageAction::SizeBilinear) {
                return None;
            }
            match &op.source_texture {
                Some(texture) if !matches!(texture, TextureRef::None | TextureRef::SolidBlack1x1) => {
                    Some(texture.clone())
                }
                _ => None,
            }
        })
    }

    pub(crate) fn transition_mask_transform<'a>(
        &'a self,
        tid: &'a LayerId,
        cache: &mut ProbeCache<'a>,
    ) -> MaskTransform {
        if let Some(hit) = cache.mask_transform.get(tid) {
            return *hit;
        }
        let mut transform = MaskTransform::default();
        for op in &self.image_log {
            if op.target.as_ref() != Some(tid) || op.status != OpStatus::Executable {
                continue;
            }
            match op.action {
                ImageAction::Reverse => transform.reverse = !transform.reverse,
                ImageAction::Horizontal => transform.flip_h = !transform.flip_h,
                ImageAction::Vertical => transform.flip_v = !transform.flip_v,
                _ => {}
            }
        }
        cache.mask_transform.insert(tid, transform);
        transform
    }
}
