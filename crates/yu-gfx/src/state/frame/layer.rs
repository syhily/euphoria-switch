use std::rc::Rc;

use crate::HoldKind;
use crate::TextureRef;
use crate::layer::LayerId;
use crate::layer::SizeU32;
use crate::state::GfxState;
use crate::state::cg::SurfaceEdit;

impl GfxState {
    pub fn layer_surface(&self, id: &LayerId) -> Option<crate::FrozenSurface> {
        self.layer_surface_with(id, None)
    }

    pub(crate) fn layer_surface_without_text(&self, id: &LayerId) -> Option<crate::FrozenSurface> {
        self.layer_surface_opt(id, None, true)
    }

    pub(crate) fn layer_surface_with(
        &self,
        id: &LayerId,
        edit: Option<&SurfaceEdit<'_>>,
    ) -> Option<crate::FrozenSurface> {
        self.layer_surface_opt(id, edit, false)
    }

    fn layer_surface_opt(
        &self,
        id: &LayerId,
        edit: Option<&SurfaceEdit<'_>>,
        ignore_text: bool,
    ) -> Option<crate::FrozenSurface> {
        let layer = self.tree.layer(id)?;
        if self.text.text_pending(id) && edit.is_none() && !ignore_text {
            return None;
        }
        if let Some(surface) = self.resident_surface(id) {
            return Some(surface);
        }
        match &layer.texture {
            TextureRef::SolidBlack1x1 => crate::FrozenFill::new(
                layer.image_size().unwrap_or(SizeU32 { width: 1, height: 1 }),
                match edit {
                    Some(SurfaceEdit::Draw(_) | SurfaceEdit::Text(..) | SurfaceEdit::Merge(..))
                        if layer.image_size().is_some() =>
                    {
                        layer.fill.unwrap_or([0, 0, 0, 255])
                    }
                    _ => layer.fill?,
                },
            )
            .map(crate::FrozenSurface::Fill),
            TextureRef::Asset(key) => match self.resident_asset(key, HoldKind::LiveSurface) {
                Some(asset) => Some(crate::FrozenSurface::Asset(asset)),
                None if self.assets.resident_assets.is_missing(key) => {
                    crate::FrozenFill::new(SizeU32 { width: 1, height: 1 }, [128, 128, 128, 0])
                        .map(crate::FrozenSurface::Fill)
                }
                None => None,
            },
            TextureRef::Snapshot(id) => self
                .surfaces
                .frozen_surface(*id)
                .map(|surface| surface.shared(HoldKind::LiveSurface)),
            TextureRef::Movie { asset, frame } => self
                .assets
                .movie_loader
                .as_ref()
                .and_then(|load| load(asset, *frame))
                .and_then(|pixels| {
                    crate::surface::FrozenAsset::from_pixels(Rc::from(asset.as_ref()), pixels)
                        .map(crate::FrozenSurface::Asset)
                }),
            _ => None,
        }
    }

    pub fn layer_surface_size(&self, id: &LayerId) -> Option<SizeU32> {
        let layer = &self.tree.nodes.get(id)?.layer;
        if layer.is_group() {
            return Some(self.set_canvas_size(id, layer));
        }
        match &layer.texture {
            TextureRef::Asset(key) => self.assets.asset_sizes.get(key.as_ref()).copied(),
            TextureRef::Snapshot(copy_id) => self.snapshot_display_size(*copy_id),
            TextureRef::Movie { asset, .. } => self.assets.movie_metas.get(asset.as_ref()).map(|meta| SizeU32 {
                width: meta.width,
                height: meta.height,
            }),
            TextureRef::Offscreen(group) => self
                .tree
                .nodes
                .get(group)
                .map(|node| self.set_canvas_size(group, &node.layer)),
            TextureRef::SolidBlack1x1 => layer.image_size().or(Some(SizeU32 { width: 1, height: 1 })),
            TextureRef::None => None,
        }
    }
}
