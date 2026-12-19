use std::collections::BTreeMap;
use std::sync::Arc;

use crate::layer::CopyId;
use crate::layer::TextureRef;
use crate::op::CopyOp;
use crate::op::ImageOp;
use crate::state::GfxState;
impl GfxState {
    pub fn frozen_surface(&self, id: CopyId) -> Option<&crate::FrozenSurface> {
        self.frozen_pixels.get(&id).map(|version| &version.surface)
    }

    pub(crate) fn indirect_readers<'a>(
        screens: &'a BTreeMap<CopyId, Arc<crate::frame::ScreenSnapshot>>,
        copies: &'a [CopyOp],
        images: &'a [ImageOp],
    ) -> impl Iterator<Item = CopyId> + 'a {
        let bases = copies.iter().filter_map(|op| op.dest_texture_before.as_ref()).chain(
            images
                .iter()
                .filter_map(|op| op.target_base.as_ref().map(|base| &base.texture)),
        );
        screens
            .values()
            .flat_map(|snap| snap.snapshot_textures.iter().copied())
            .chain(bases.filter_map(|texture| match texture {
                TextureRef::Snapshot(id) => Some(*id),
                _ => None,
            }))
    }

    pub(crate) fn retire_orphan_copies(&mut self) {
        let mut orphaned: rustc_hash::FxHashSet<_> = self
            .copy_log
            .iter()
            .filter(|op| !self.nodes.contains_key(&op.dest) && !self.snapshot_reads.contains_key(&op.id))
            .map(|op| op.id)
            .collect();
        if orphaned.is_empty() {
            return;
        }
        for id in Self::indirect_readers(&self.screen_snapshots, &self.copy_log, &self.image_log) {
            orphaned.remove(&id);
        }
        if orphaned.is_empty() {
            return;
        }
        for node in self.nodes.values() {
            if let TextureRef::Snapshot(id) = node.layer.texture {
                orphaned.remove(&id);
            }
            if let Some(id) = node.layer.display_rect {
                orphaned.remove(&id);
            }
        }
        if !orphaned.is_empty() {
            self.prune_copy_log(|op| orphaned.contains(&op.id));
        }
    }

    pub(crate) fn retire_frozen_pixels(&mut self) {
        if self.frozen_pixels.is_empty() {
            self.image_results.clear();
            return;
        }
        let mut pinned = None;
        self.frozen_pixels.retain(|id, version| {
            if self
                .nodes
                .get(&version.owner)
                .is_some_and(|node| node.layer.texture == TextureRef::Snapshot(*id))
                || self.snapshot_reads.contains_key(id)
            {
                return true;
            }
            pinned
                .get_or_insert_with(|| {
                    Self::indirect_readers(&self.screen_snapshots, &self.copy_log, &self.image_log)
                        .collect::<rustc_hash::FxHashSet<_>>()
                })
                .contains(id)
        });
        self.image_results
            .retain(|_, result| self.frozen_pixels.contains_key(&result.result));
    }
}
