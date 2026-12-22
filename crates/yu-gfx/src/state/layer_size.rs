use crate::TextureRef;
use crate::layer::Layer;
use crate::layer::LayerId;
use crate::layer::SizeU32;
use crate::state::GfxState;

impl GfxState {
    pub fn effective_layer_size(&self, id: &LayerId, layer: &Layer) -> SizeU32 {
        if layer.is_group() {
            return self.set_canvas_size(id, layer);
        }
        if let (Ok(width), Ok(height)) = (self.query_layer_size(layer, true), self.query_layer_size(layer, false))
            && (width > 0 || height > 0)
        {
            return SizeU32 {
                width: u32::try_from(width).unwrap_or(0),
                height: u32::try_from(height).unwrap_or(0),
            };
        }
        match &layer.texture {
            TextureRef::Asset(key) => self
                .resident_assets
                .freeze(key)
                .map(|asset| crate::FrozenSurface::Asset(asset).size()),
            _ => None,
        }
        .or_else(|| layer.image_size())
        .unwrap_or(SizeU32 { width: 1, height: 1 })
    }
}
