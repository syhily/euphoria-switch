use std::collections::BTreeSet;
use std::rc::Rc;

use crate::Op;
use crate::layer::CopyId;
use crate::layer::LayerId;
use crate::layer::SizeU32;
use crate::layer::TextureRef;
use crate::op::CopyRegion;
use crate::pass::Pass;
use crate::pass::PassTarget;
use crate::state::GfxState;
use crate::state::ProbeCache;
use crate::state::cg::snapshot_region_display;

impl GfxState {
    pub(crate) fn snapshot_display_size(&self, id: CopyId) -> Option<SizeU32> {
        let mut current = id;
        let mut regions: Vec<CopyRegion> = Vec::new();
        for _ in 0..64 {
            let mut base = None;
            if let Some(surface) = self.frozen_surface(current) {
                base = Some(surface.size());
            } else if let Some(size) = self.snapshot_sizes.get(&current) {
                base = Some(*size);
            } else if let Some(file) = self.snapshot_files.get(&current)
                && let Some(size) = self.asset_sizes.get(file.as_ref())
            {
                let region = self.snapshot_regions.get(&current).copied().unwrap_or(CopyRegion::Full);
                base = snapshot_region_display(*size, region).map(|(display, _)| display);
            }
            if let Some(mut size) = base {
                for region in regions.iter().rev() {
                    size = snapshot_region_display(size, *region)?.0;
                }
                return Some(size);
            }
            let source = self.snapshot_sources.get(&current)?;
            regions.push(self.snapshot_regions.get(&current).copied().unwrap_or(CopyRegion::Full));
            current = *source;
        }
        None
    }

    #[cfg(feature = "capture-probe")]
    pub fn watch_screen_copy(&self, dest: LayerId) {
        self.screen_probe.replace(Some((dest, None)));
    }

    #[cfg(feature = "capture-probe")]
    pub fn take_screen_copy(&self) -> Option<crate::FrozenSurface> {
        self.screen_probe.take()?.1
    }

    pub fn screen_snapshot_requests(&self) -> u64 {
        self.screen_snapshot_requests
    }

    #[must_use]
    pub fn screen_contract_key_builds(&self) -> u64 {
        self.screen_contract_key_builds.get()
    }

    #[must_use]
    pub fn screen_contract_key_cache_hits(&self) -> u64 {
        self.screen_contract_key_cache_hits.get()
    }

    pub fn capture_screen_snapshot(&mut self) -> Option<Rc<crate::frame::ScreenSnapshot>> {
        self.screen_snapshot_requests += 1;
        let mut passes = Vec::new();
        let produced = self.surface_producers();
        let mut probe = ProbeCache::default();
        let mut scratch = crate::state::frame::tree::FrameTreeScratch::default();
        let tree = crate::state::frame::tree::FrameTree::build(self, &mut scratch);
        let mut emitted_flags = Vec::new();
        tree.build_group_passes(&mut passes, &mut emitted_flags, &produced, &mut probe);
        let mut screen_ops = Vec::new();
        if self.windows.get(&0).is_none_or(|w| w.visible) {
            let main = self
                .windows
                .get(&0)
                .and_then(|w| w.layer_set.as_ref())
                .unwrap_or(&self.config.main_layer_set);
            if let Some(main_idx) = tree.index_of(main) {
                if tree.node_at(main_idx).layer.is_group() {
                    tree.emit_children_ops(main_idx, &mut screen_ops, &emitted_flags, &produced, &mut probe);
                } else {
                    tree.emit_node_ops(main_idx, &mut screen_ops, &emitted_flags, &produced, &mut probe);
                }
            }
        }
        passes.push(Pass {
            target: PassTarget::Screen,
            ops: screen_ops,
            clear: Some(self.config.clear),
        });

        let text_draws = self.text_draws_now();
        let text_revisions = self.text_revisions_now();
        let text_layout = self.text_layout_now();
        let contract_key = self.cached_screen_contract_key();
        if self.last_screen_key.get() == Some(contract_key) {
            return None;
        }
        if let Some((cached_key, cached)) = &self.last_screen_capture
            && *cached_key == contract_key
        {
            return Some(Rc::clone(cached));
        }
        let layers = self.nodes.values().map(|n| Rc::clone(&n.layer)).collect();

        let mut snapshot_textures = BTreeSet::new();
        let mut add = |texture: &TextureRef| {
            if let TextureRef::Snapshot(id) = texture {
                snapshot_textures.insert(*id);
            }
        };
        for pass in &passes {
            for op in &pass.ops {
                match op {
                    Op::Layer(layer) => add(&layer.texture),
                    Op::Group(group) => add(&group.layer.texture),
                    Op::Transition(t) => {
                        add(&t.from);
                        if let Some(to) = &t.to {
                            add(to);
                        }
                    }
                    Op::Mask(mask) => add(&mask.layer.texture),
                    Op::Copy(_) | Op::Image(_) => {}
                }
            }
        }

        let mut layer_ids: BTreeSet<LayerId> = BTreeSet::new();
        for pass in &passes {
            if let PassTarget::Offscreen(id) = &pass.target {
                layer_ids.insert(id.clone());
            }
            for op in &pass.ops {
                Self::for_each_op_layer(op, |id| {
                    layer_ids.insert(id.clone());
                });
            }
        }
        for draw in text_draws.iter() {
            layer_ids.insert(draw.target.clone());
        }
        if let Some(target) = text_layout.as_ref().and_then(|l| l.target.clone()) {
            layer_ids.insert(target);
        }
        Some(Rc::new(crate::frame::ScreenSnapshot {
            layers,
            passes,
            text_draws,
            text_revisions,
            text_layout,
            snapshot_textures,
            layer_ids,
            contract_key,
            frame: self.frame,
        }))
    }

    pub(crate) fn cached_screen_contract_key(&self) -> u64 {
        let epoch = self.screen_contract_epoch.get();
        if let Some((cached_epoch, key)) = *self.screen_contract_cache.borrow()
            && cached_epoch == epoch
        {
            self.screen_contract_key_cache_hits
                .set(self.screen_contract_key_cache_hits.get() + 1);
            return key;
        }
        self.screen_contract_key_builds
            .set(self.screen_contract_key_builds.get() + 1);
        let key = epoch;
        self.screen_contract_cache.replace(Some((epoch, key)));
        key
    }

    pub(crate) fn snapshot_texture_ids(&self) -> BTreeSet<CopyId> {
        self.screen_snapshots
            .values()
            .filter(|snap| snap.frame.saturating_add(1) >= self.frame)
            .flat_map(|snap| snap.snapshot_textures.iter().copied())
            .collect()
    }

    pub fn snapshot_meta_len(&self) -> (usize, usize) {
        (self.snapshot_sizes.len(), self.snapshot_files.len())
    }
}
