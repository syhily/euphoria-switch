mod apply;
pub(crate) mod copy;
mod freeze;
mod image;
mod prebound;
mod swap;
mod text;
mod transition;
mod update;

pub use copy::CopyOffsetPair;
pub(crate) use prebound::CgActSlot;
pub(crate) use prebound::classify_cgact_slot;

use crate::HoldKind;
use crate::TextureRef;
use crate::layer::Layer;
use crate::state::GfxState;
use crate::state::ScaleEdit;
use crate::state::cg::SurfaceEdit;

impl GfxState {
    pub(crate) fn layer_pixel_alpha(&self, layer: &Layer) -> bool {
        if layer.alpha_aware {
            return true;
        }
        let TextureRef::Asset(key) = &layer.texture else {
            return false;
        };
        if !self.assets.resident_assets.has_alpha_channel(key) && !self.assets.resident_assets.is_missing(key) {
            let probed = self.assets.probe_alpha_channel(key).is_some();
            if !probed {
                self.resident_asset(key, HoldKind::Cache);
            }
        }
        self.assets.resident_assets.has_alpha_channel(key)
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
