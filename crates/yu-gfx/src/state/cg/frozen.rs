use crate::layer::CopyId;
use crate::state::GfxState;

impl GfxState {
    pub fn frozen_surface(&self, id: CopyId) -> Option<&crate::FrozenSurface> {
        self.frozen_pixels.get(&id).map(|version| &version.surface)
    }

    pub(crate) fn snapshot_display_size(&self, id: CopyId) -> Option<crate::SizeU32> {
        self.frozen_surface(id).map(crate::FrozenSurface::size)
    }

    pub(crate) fn retire_frozen_pixels(&mut self) {
        self.frozen_pixels.retain(|id, version| {
            self.nodes.get(&version.owner).is_some_and(|node| {
                node.layer.texture == crate::TextureRef::Snapshot(*id) || node.layer.display_rect == Some(*id)
            })
        });
    }
}
