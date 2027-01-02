use crate::HoldKind;
use crate::layer::LayerId;
use crate::layer::TextureRef;
use crate::op::CopyRegion;
use crate::state::GfxState;

impl GfxState {
    pub fn layer_fill(&self, id: &LayerId) -> Option<crate::FrozenFill> {
        match self.layer_surface(id)? {
            crate::FrozenSurface::Fill(fill) => Some(fill),
            _ => None,
        }
    }

    pub(crate) fn freeze_glyph_input(
        &self,
        source: &LayerId,
        region: CopyRegion,
    ) -> Result<Option<crate::FrozenSurface>, ()> {
        let Some(layer) = self.tree.layer(source) else {
            return Ok(None);
        };
        let TextureRef::Asset(key) = &layer.texture else {
            return Ok(self.layer_surface(source));
        };
        if let Some(asset) = self.assets.resident_assets.freeze(key, HoldKind::Snapshot) {
            return Ok(Some(crate::FrozenSurface::Asset(asset)));
        }
        let Some(load) = self.text.glyph_loader.as_ref() else {
            return Ok(None);
        };
        if region == CopyRegion::Full
            && self
                .assets
                .asset_size(key)
                .is_some_and(|s| s.width > 512 || s.height > 512)
        {
            return Ok(None);
        }
        let pixels = load(key).ok_or(())?;
        let asset = crate::FrozenAsset::from_pixels(std::rc::Rc::from(&key[..]), pixels).ok_or(())?;
        Ok(Some(crate::FrozenSurface::Asset(asset)))
    }
}
