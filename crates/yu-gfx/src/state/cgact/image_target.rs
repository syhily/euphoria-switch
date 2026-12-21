use std::rc::Rc;

use crate::TextureRef;
use crate::layer::Layer;
use crate::layer::LayerId;
use crate::layer::LayerKind;
use crate::layer::SizeU32;
use crate::op::ImageAction;
use crate::op::ImageOp;
use crate::op::ImageTargetBase;
use crate::state::GfxState;
use crate::state::ScaleEdit;
use crate::state::cg::SurfaceEdit;

impl GfxState {
    pub(crate) fn layer_pixel_alpha(&self, layer: &Layer) -> bool {
        if layer.alpha_aware {
            return true;
        }
        match &layer.texture {
            TextureRef::Asset(key) => {
                if !self.resident_assets.has_alpha_channel(key) && !self.resident_assets.is_missing(key) {
                    self.resident_asset(key);
                }
                self.resident_assets.has_alpha_channel(key)
            }
            _ => false,
        }
    }

    pub(crate) fn image_target_base(&self, target: &LayerId) -> Option<ImageTargetBase> {
        self.nodes.get(target).map(|n| ImageTargetBase {
            texture: n.layer.texture.clone(),
            fill: n.layer.fill,
            size: n.layer.image_size(),
        })
    }

    pub(crate) fn set_scaled_size(&mut self, id: &LayerId, size: SizeU32) {
        if let Some(node) = self.nodes.get_mut(id) {
            let layer = Rc::make_mut(&mut node.layer);
            layer.kind = LayerKind::Image { size: Some(size) };
            layer.display_rect = None;
            self.invalidate_order(id);
        }
    }

    pub(crate) fn scale_identity(edit: &SurfaceEdit<'_>) -> Option<ScaleEdit> {
        match edit {
            SurfaceEdit::Scale(_, size, linear, region) => Some(ScaleEdit::Scale {
                size: *size,
                linear: *linear,
                region: *region,
            }),
            SurfaceEdit::ScaleHundredths(_, size, region) => Some(ScaleEdit::Hundredths {
                size: *size,
                region: *region,
            }),
            SurfaceEdit::Size4(_, size, region, supersample) => Some(ScaleEdit::Size4 {
                size: *size,
                region: *region,
                supersample: *supersample,
            }),
            _ => None,
        }
    }

    pub(crate) fn transition_covers_target(&self, op: &ImageOp) -> bool {
        let is_t2 = op.action == ImageAction::Other("transition2");
        let anchored_t1 = op.action == ImageAction::Other("transition") && (op.x.is_some() || op.y.is_some());
        if !is_t2 && !anchored_t1 {
            return false;
        }
        let target = op.target.as_ref().unwrap_or(&op.source);
        if target == &op.source || op.source2.as_ref() == Some(target) || op.source3.as_ref() == Some(target) {
            return false;
        }
        let Some(target_size) = self.layer_surface_size(target) else {
            return false;
        };
        if target_size.width == 0 || target_size.height == 0 {
            return false;
        }

        for old in &self.image_log {
            if old.action.is_scale() {
                let old_target = old.target.as_ref().unwrap_or(&old.source);
                if old_target == target || old_target == &op.source {
                    return false;
                }
            }
        }
        let Some(from_size) = self.layer_surface_size(&op.source) else {
            return false;
        };
        if from_size.width == 0 || from_size.height == 0 {
            return false;
        }
        let dx = op.x.map_or(0, |v| v.round() as i64);
        let dy = op.y.map_or(0, |v| v.round() as i64);
        let x_start = dx.max(0);
        let y_start = dy.max(0);
        let x_end = dx.saturating_add(i64::from(from_size.width));
        let y_end = dy.saturating_add(i64::from(from_size.height));
        x_start == 0 && y_start == 0 && x_end >= i64::from(target_size.width) && y_end >= i64::from(target_size.height)
    }
}
