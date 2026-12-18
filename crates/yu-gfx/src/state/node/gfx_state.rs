use super::*;
impl GfxState {
    pub(crate) fn w0() -> LayerId {
        LayerId::new(b":/W0".to_vec())
    }

    pub(crate) fn is_main_group(&self, id: &LayerId) -> bool {
        self.windows
            .get(&0)
            .and_then(|w| w.layer_set.as_ref())
            .unwrap_or(&self.config.main_layer_set)
            == id
    }

    pub(crate) fn is_window_root(&self, id: &LayerId) -> bool {
        self.is_main_group(id)
            || self
                .windows
                .values()
                .any(|w| w.layer_set.as_ref() == Some(id))
    }

    pub(crate) fn set_canvas_size(&self, id: &LayerId, layer: &Layer) -> SizeU32 {
        layer.group_size().unwrap_or_else(|| {
            if self.is_window_root(id) {
                viewport_to_size(self.config.viewport)
            } else {
                SizeU32 {
                    width: 0,
                    height: 0,
                }
            }
        })
    }

    pub(crate) fn resolved_owned(&self, command: &str, args: &[ArgValue]) -> Vec<OwnedArg> {
        let names = self.params.names_for(command).unwrap_or(&[]);

        let mut out = Vec::with_capacity(args.len());
        for a in args {
            out.push(OwnedArg {
                name: names.get(usize::from(a.slot)).cloned().flatten(),
                slot: a.slot,
                value: a.value.clone(),
            });
        }
        out
    }

    pub fn take_preloads(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.preload_pending)
            .into_iter()
            .collect()
    }

    pub(crate) fn next_seq(&mut self) -> u64 {
        let s = self.seq;
        self.seq += 1;
        s
    }

    pub fn next_copy(&mut self) -> u64 {
        let c = self.copy_seq;
        self.copy_seq += 1;
        c
    }

    pub(crate) fn next_texture_seq(&mut self) -> u64 {
        let s = self.texture_seq;
        self.texture_seq += 1;
        s
    }

    pub(crate) fn ensure_w0(&mut self) {
        let w0 = Self::w0();
        if self.nodes.contains_key(&w0) {
            return;
        }
        let layer = Layer {
            id: w0.clone(),
            seq: self.next_seq(),
            z: 0,
            alpha: 256,
            pending_alpha: 0,
            pending_alpha_dirty: false,
            blend: BlendMode::Normal,
            visible: true,
            pending_visible: false,
            pending_visible_dirty: false,
            kind: LayerKind::Group {
                size: Some(viewport_to_size(self.config.viewport)),
            },
            texture: TextureRef::None,
            display_rect: None,
            fill: None,
            parts: Vec::new(),
            transform: Default::default(),
            mask: None,
            transition: None,
            clip: None,
            tex: 0,
            alpha_aware: false,
            movie: None,
            status: LayerStatus::Executable,
            texture_status: LayerStatus::Executable,
            param_status: LayerStatus::Executable,
            extra: BTreeMap::new(),
        };
        *self.frame_order.get_mut() = None;
        self.roots.insert(w0.clone());
        self.nodes.insert(
            w0,
            Node {
                layer: Arc::new(layer),
                parent: None,
                children: rustc_hash::FxHashSet::default(),
                order: std::cell::RefCell::new(None),
                composite: Default::default(),
            },
        );
    }

    pub(crate) fn parent_group_exists(&self, path: &LayerId) -> bool {
        let Some(parent) = path::parent(path) else {
            return true;
        };
        if path::is_root(&parent) {
            return true;
        }
        self.nodes
            .get(&parent)
            .is_some_and(|node| node.layer.is_group())
    }

    pub fn create_group(&mut self, path: &LayerId) {
        if self.nodes.contains_key(path) {
            return;
        }
        self.baked_images.borrow_mut().remove(path);
        let layer = Layer {
            id: path.clone(),
            seq: self.next_seq(),
            z: 0,
            alpha: 256,
            pending_alpha: 0,
            pending_alpha_dirty: false,
            blend: BlendMode::Normal,
            visible: true,
            pending_visible: false,
            pending_visible_dirty: false,
            kind: LayerKind::Group { size: None },
            texture: TextureRef::None,
            display_rect: None,
            fill: None,
            parts: Vec::new(),
            transform: Default::default(),
            mask: None,
            transition: None,
            clip: None,
            tex: 0,
            alpha_aware: false,
            movie: None,
            status: LayerStatus::Executable,
            texture_status: LayerStatus::Executable,
            param_status: LayerStatus::Executable,
            extra: BTreeMap::new(),
        };
        self.insert_node(path, layer);
    }

    pub(crate) fn resize_layer_record(&mut self, dest: &LayerId, new_w: i64, new_h: i64) {
        if let Some(node) = self.nodes.get_mut(dest) {
            let layer = Arc::make_mut(&mut node.layer);
            layer.kind = LayerKind::Image {
                size: Some(SizeU32 {
                    width: new_w as u32,
                    height: new_h as u32,
                }),
            };
            layer.display_rect = None;
            self.invalidate_order(dest);
        }
    }

    pub(crate) fn insert_node(&mut self, path: &LayerId, layer: Layer) {
        self.pending_removed.remove(path);
        let parent = path::parent(path).filter(|p| !path::is_root(p));
        *self.frame_order.get_mut() = None;
        self.nodes.insert(
            path.clone(),
            Node {
                layer: Arc::new(layer),
                parent: parent.clone(),
                children: rustc_hash::FxHashSet::default(),
                order: std::cell::RefCell::new(None),
                composite: Default::default(),
            },
        );
        if let Some(parent) = parent {
            if let Some(p) = self.nodes.get_mut(&parent) {
                p.children.insert(path.clone());

                *p.order.borrow_mut() = None;
            }

            self.invalidate_order(&parent);
        } else {
            self.roots.insert(path.clone());
        }
    }

    pub fn remove_subtree(&mut self, path: &LayerId) -> BTreeSet<LayerId> {
        *self.frame_order.get_mut() = None;
        let mut removed = BTreeSet::new();
        let mut stack = vec![path.clone()];
        while let Some(p) = stack.pop() {
            if let Some(node) = self.nodes.remove(&p) {
                if node.parent.is_none() {
                    self.roots.remove(&p);
                }
                removed.insert(p.clone());

                stack.extend(node.children);
            }
        }
        if let Some(parent) = path::parent(path).filter(|p| !path::is_root(p)) {
            if let Some(p) = self.nodes.get_mut(&parent) {
                p.children.remove(path);
                *p.order.borrow_mut() = None;
            }

            self.invalidate_order(&parent);
        }

        removed
    }

    pub(crate) fn flush_pending_removals(&mut self) {
        if self.pending_removed.is_empty() {
            return;
        }
        let removed = std::mem::take(&mut self.pending_removed);
        self.drop_ops_for(&removed);
        self.glyph_chains.retain(|id, _| !removed.contains(id));

        self.layer_tail.retain(|id, _| !removed.contains(id));
    }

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
