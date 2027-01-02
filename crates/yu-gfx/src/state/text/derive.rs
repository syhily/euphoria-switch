use crate::TextureRef;
use crate::layer::LayerId;
use crate::state::GfxState;
use crate::state::text::GlyphChain;

impl GfxState {
    pub(crate) fn derive_chain_from_copy(&self, dest: &LayerId) -> Result<GlyphChain, &'static str> {
        let node = self.tree.nodes.get(dest).ok_or("dest missing")?;
        if node.layer.is_group() {
            return Err("dest is group");
        }
        let TextureRef::Snapshot(copy_id) = node.layer.texture else {
            return Err("dest texture not snapshot");
        };
        let surface = self.surfaces.frozen_surface(copy_id).ok_or("copy pixels missing")?;
        let key = surface.source_file().ok_or("copy source not a single asset")?.clone();
        let canvas = surface.canvas();
        let (origin, covered) = match surface {
            crate::FrozenSurface::Asset(asset) => asset.region(),
            crate::FrozenSurface::Fill(_) => return Err("copy source not an asset"),
        };
        let (asset, cell, width, height) = if origin == (0, 0) && covered == canvas {
            (key.to_vec(), None, canvas.width, canvas.height)
        } else {
            (
                key.to_vec(),
                Some((origin.0, origin.1, covered.width, covered.height)),
                covered.width,
                covered.height,
            )
        };

        if cell.is_some() && (width == 0 || height == 0) {
            return Err("zero size");
        }
        let tint = None;
        Ok(GlyphChain {
            asset,
            cell,
            width,
            height,
            tint,
            merged: false,
        })
    }
}
