mod apply;
pub(crate) mod copy;
mod freeze;
mod image;
mod prebound;
mod swap;
mod text;
mod transition;
mod update;

use std::rc::Rc;

pub use copy::CopyOffsetPair;
pub(crate) use prebound::CgActSlot;
pub(crate) use prebound::classify_cgact_slot;

use crate::TextureRef;
use crate::layer::Layer;
use crate::layer::LayerId;
use crate::layer::LayerKind;
use crate::layer::SizeU32;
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
                if !self.assets.resident_assets.has_alpha_channel(key) && !self.assets.resident_assets.is_missing(key) {
                    self.resident_asset(key);
                }
                self.assets.resident_assets.has_alpha_channel(key)
            }
            _ => false,
        }
    }

    pub(crate) fn set_scaled_size(&mut self, id: &LayerId, size: SizeU32) {
        if let Some(node) = self.tree.nodes.get_mut(id) {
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
}
