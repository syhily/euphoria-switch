use super::*;

impl GfxState {
    pub fn layer_surface(&self, id: &LayerId) -> Option<crate::FrozenSurface> {
        self.layer_surface_with(id, None)
    }

    pub(crate) fn layer_surface_with(
        &self,
        id: &LayerId,
        edit: Option<&SurfaceEdit<'_>>,
    ) -> Option<crate::FrozenSurface> {
        let layer = self.layer(id)?;
        if self.surface_has_pending_draws(id) {
            return None;
        }
        match &layer.texture {
            TextureRef::SolidBlack1x1 => crate::FrozenFill::new(
                layer.image_size().unwrap_or(SizeU32 {
                    width: 1,
                    height: 1,
                }),
                match edit {
                    Some(SurfaceEdit::Draw(_) | SurfaceEdit::Merge(..))
                        if layer.image_size().is_some() =>
                    {
                        layer.fill.unwrap_or([0, 0, 0, 255])
                    }
                    _ => layer.fill?,
                },
            )
            .map(crate::FrozenSurface::Fill),
            TextureRef::Asset(key) => match self.resident_asset(key) {
                Some(asset) => Some(crate::FrozenSurface::Asset(asset)),
                None if self.resident_assets.is_missing(key) => crate::FrozenFill::new(
                    SizeU32 {
                        width: 1,
                        height: 1,
                    },
                    [128, 128, 128, 0],
                )
                .map(crate::FrozenSurface::Fill),
                None => None,
            },
            TextureRef::Snapshot(id) => self.frozen_surface(*id).cloned(),
            _ => None,
        }
    }

    #[must_use]
    pub fn layer_snapshot(&self) -> Vec<(String, i64, i16, bool, f64, f64)> {
        let mut out: Vec<(String, i64, i16, bool, f64, f64)> = self
            .nodes
            .values()
            .map(|n| {
                (
                    n.layer.id.display(),
                    n.layer.z,
                    n.layer.alpha,
                    n.layer.visible,
                    n.layer.transform.x,
                    n.layer.transform.y,
                )
            })
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    pub fn layer_surface_size(&self, id: &LayerId) -> Option<SizeU32> {
        let layer = &self.nodes.get(id)?.layer;
        if layer.is_group() {
            return Some(self.set_canvas_size(id, layer));
        }
        match &layer.texture {
            TextureRef::Asset(key) => self.asset_sizes.get(key).copied(),
            TextureRef::Snapshot(copy_id) => self.snapshot_display_size(*copy_id),
            TextureRef::Movie { asset, .. } => self.movie_metas.get(asset).map(|meta| SizeU32 {
                width: meta.width,
                height: meta.height,
            }),
            TextureRef::Offscreen(group) => self
                .nodes
                .get(group)
                .map(|node| self.set_canvas_size(group, &node.layer)),
            TextureRef::SolidBlack1x1 => layer.image_size().or(Some(SizeU32 {
                width: 1,
                height: 1,
            })),
            TextureRef::None => None,
        }
    }
}
