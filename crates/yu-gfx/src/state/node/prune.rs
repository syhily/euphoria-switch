use super::*;
impl GfxState {
    pub(crate) fn drop_ops_for(&mut self, removed: &rustc_hash::FxHashSet<LayerId>) {
        if removed
            .iter()
            .any(|id| self.copy_dest_counts.contains_key(id))
        {
            self.prune_copy_log(|c| removed.contains(&c.dest));
        }
        if removed.is_empty() {
            return;
        }

        let no_image_ops = !removed
            .iter()
            .any(|id| self.image_target_counts.contains_key(id));
        let mut needed: rustc_hash::FxHashSet<LayerId> = rustc_hash::FxHashSet::default();

        if !no_image_ops {
            for copy in &self.copy_log {
                if let CopySource::Layer(id) = &copy.source {
                    if removed.contains(id) {
                        needed.insert(id.clone());
                    }
                }
            }
        }
        let mut keep = vec![true; self.image_log.len()];
        if !no_image_ops {
            let snapshot_layers: Option<std::rc::Rc<std::collections::HashSet<LayerId>>> =
                if self.screen_snapshots.is_empty() {
                    None
                } else {
                    let rev = self.snapshot_layers_rev;
                    let mut cache = self.snapshot_layers_cache.borrow_mut();
                    if cache
                        .as_ref()
                        .is_none_or(|(cached_rev, _)| *cached_rev != rev)
                    {
                        let set: std::collections::HashSet<LayerId> = self
                            .screen_snapshots
                            .values()
                            .flat_map(|snap| snap.layer_ids.iter().cloned())
                            .collect();
                        *cache = Some((rev, std::rc::Rc::new(set)));
                    }
                    cache.as_ref().map(|(_, set)| std::rc::Rc::clone(set))
                };
            for i in (0..self.image_log.len()).rev() {
                let op = &self.image_log[i];

                let target = op.target.as_ref().unwrap_or(&op.source);
                if removed.contains(target) && !needed.contains(target) {
                    let in_snapshot = snapshot_layers
                        .as_ref()
                        .is_some_and(|set| set.contains(target));
                    if in_snapshot {
                        needed.insert(target.clone());
                    } else {
                        keep[i] = false;
                        continue;
                    }
                }
                if removed.contains(&op.source) {
                    needed.insert(op.source.clone());
                }
            }
        }
        if keep.iter().any(|keep| !*keep) {
            let mut dropped: Vec<ImageOp> = Vec::new();
            let mut index = 0usize;
            self.image_log.retain(|op| {
                let result = keep.get(index).copied().unwrap_or(true);
                index += 1;
                if !result {
                    dropped.push(op.clone());
                }
                result
            });
            for op in &dropped {
                self.index_forget_image(op);
            }
        }

        if removed
            .iter()
            .any(|id| self.copy_dest_counts.contains_key(id))
        {
            self.prune_copy_log(|c| removed.contains(&c.dest));
        }
    }

    pub(crate) fn prune_replaced_copy(&mut self, dest: &LayerId, current: CopyId) {
        match self.copy_dest_counts.get(dest).copied() {
            Some(1) => return,
            Some(2) if self.copy_log_dropped == 0 => {}
            _ => return self.prune_copy_log(|c| c.dest == *dest && c.id != current),
        }
        let prev = self
            .copy_log
            .last()
            .and_then(|op| match &op.dest_texture_before {
                Some(TextureRef::Snapshot(id)) => {
                    self.copy_log.binary_search_by_key(id, |c| c.id).ok()
                }
                _ => None,
            });
        let is_previous = |op: &CopyOp| op.dest == *dest && op.id != current;
        let Some(pos) = prev
            .filter(|&pos| is_previous(&self.copy_log[pos]))
            .or_else(|| self.copy_log.iter().rposition(is_previous))
        else {
            return self.prune_copy_log(is_previous);
        };
        let id = self.copy_log[pos].id;
        if self.screen_snapshots.contains_key(&id)
            || self
                .screen_snapshots
                .values()
                .any(|snap| snap.snapshot_textures.contains(&id))
        {
            return self.prune_copy_log(|c| c.dest == *dest && c.id != current);
        }
        let source = Some(TextureRef::Snapshot(id));
        if self.image_log.iter().any(|op| op.source_texture == source)
            || self
                .copy_log
                .iter()
                .any(|op| op.id != id && op.source_texture == source)
        {
            return;
        }
        let old = self.copy_log.remove(pos);
        self.index_forget_copy(&old);
        self.release_copy_metadata(id);
    }

    pub(crate) fn prune_copy_log(&mut self, remove: impl Fn(&CopyOp) -> bool) {
        let count = self.copy_log.len();

        if !self.copy_log.iter().any(&remove) {
            return;
        }

        let mut keep: Vec<bool> = (0..count)
            .map(|i| {
                let copy = &self.copy_log[i];

                let dest_holds = self.nodes.get(&copy.dest).is_some_and(
                    |n| matches!(n.layer.texture, TextureRef::Snapshot(id) if id == copy.id),
                );
                !remove(copy)
                    || dest_holds
                    || self
                        .screen_snapshots
                        .get(&copy.id)
                        .is_some_and(|snapshot| snapshot.frame == self.frame)
            })
            .collect();

        loop {
            let live: rustc_hash::FxHashSet<CopyId> = self
                .copy_log
                .iter()
                .zip(&keep)
                .filter(|(_, keep)| **keep)
                .map(|(copy, _)| copy.id)
                .collect();
            let mut needed: rustc_hash::FxHashSet<CopyId> = rustc_hash::FxHashSet::default();

            for image in &self.image_log {
                if let Some(TextureRef::Snapshot(id)) = &image.source_texture {
                    needed.insert(*id);
                }
            }
            for (copy, keep) in self.copy_log.iter().zip(&keep) {
                if !*keep {
                    continue;
                }
                if let Some(TextureRef::Snapshot(id)) = &copy.source_texture {
                    needed.insert(*id);
                }
            }

            if !self.screen_snapshots.is_empty() {
                for (id, snapshot) in &self.screen_snapshots {
                    if live.contains(id) {
                        needed.extend(snapshot.snapshot_textures.iter().copied());
                    }
                }
            }
            let mut changed = false;
            for (copy, keep) in self.copy_log.iter().zip(&mut keep) {
                if !*keep && needed.contains(&copy.id) {
                    *keep = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let mut index = 0usize;
        self.copy_log.retain(|_| {
            let result = match keep.get(index) {
                Some(keep_it) => *keep_it,
                None => true,
            };
            index += 1;
            result
        });

        self.rebuild_log_indices();

        let live: rustc_hash::FxHashSet<CopyId> = self.copy_log.iter().map(|c| c.id).collect();
        self.baked_copies
            .borrow_mut()
            .retain(|id| live.contains(id));
        self.screen_snapshots
            .retain(|id, snapshot| live.contains(id) || snapshot.frame == self.frame);
        self.snapshot_layers_rev = self.snapshot_layers_rev.wrapping_add(1);

        self.snapshot_sizes.retain(|id, _| live.contains(id));
        self.snapshot_origins.retain(|id, _| live.contains(id));
        self.snapshot_files.retain(|id, _| live.contains(id));
        self.snapshot_sources.retain(|id, _| live.contains(id));
        self.snapshot_regions.retain(|id, _| live.contains(id));
    }
}
