use super::*;

impl GfxState {
    fn frame_old_copy_base(&self, op: &ImageOp) -> Option<CopyId> {
        let target = op.target.as_ref().unwrap_or(&op.source);
        if target != &op.source {
            return None;
        }
        let Some(TextureRef::Snapshot(id)) = &op.source_texture else {
            return None;
        };
        let layer = &self.nodes.get(target)?.layer;
        (layer.texture != TextureRef::Snapshot(*id)).then_some(*id)
    }

    pub(super) fn plan_snapshots<'a>(&'a self, parts: &mut FrameParts<'a>) {
        let pin_snap_tex = self.snapshot_texture_ids();
        let baked_copies = self.baked_copies.borrow();
        let mut consumed_snapshots = rustc_hash::FxHashSet::default();
        for node in self.nodes.values() {
            if let TextureRef::Snapshot(id) = node.layer.texture {
                parts.needed_snapshots.insert(id);
                if self.screen_snapshots.contains_key(&id) && !baked_copies.contains(&id) {
                    consumed_snapshots.insert(id);
                }
            }
        }

        parts
            .needed_snapshots
            .extend(self.image_log.iter().filter_map(|i| {
                if self.frame_old_copy_base(i).is_some() {
                    return None;
                }

                let target = i.target.as_ref().unwrap_or(&i.source);

                let node = self.nodes.get(target)?;

                let baked =
                    self.baked_images
                        .borrow()
                        .get(target)
                        .is_some_and(|(texture, alpha, seq)| {
                            *texture == node.layer.texture
                                && *alpha == node.layer.alpha
                                && i.seq <= *seq
                        });
                if baked {
                    return None;
                }
                match &i.source_texture {
                    Some(TextureRef::Snapshot(id)) => Some(*id),
                    _ => None,
                }
            }));
        parts.needed_snapshots.extend(pin_snap_tex.iter().copied());

        let mut pending: Vec<CopyId> = parts.needed_snapshots.iter().copied().collect();
        while let Some(id) = pending.pop() {
            let Ok(index) = self.copy_log.binary_search_by_key(&id, |c| c.id) else {
                continue;
            };
            let Some(TextureRef::Snapshot(parent)) = &self.copy_log[index].source_texture else {
                continue;
            };
            if parts.needed_snapshots.insert(*parent) {
                pending.push(*parent);
            }
        }

        for copy in &self.copy_log {
            if let Some(TextureRef::Snapshot(id)) = &copy.source_texture {
                if (self.nodes.contains_key(&copy.dest)
                    || parts.needed_snapshots.contains(&copy.id))
                    && self.screen_snapshots.contains_key(id)
                    && !baked_copies.contains(id)
                {
                    consumed_snapshots.insert(*id);
                }
            }
        }
        parts.snapshot_layers = if consumed_snapshots.is_empty() {
            rustc_hash::FxHashSet::default()
        } else {
            consumed_snapshots
                .iter()
                .filter_map(|id| self.screen_snapshots.get(id))
                .flat_map(|snap| snap.layer_ids.iter().cloned())
                .collect()
        };
    }

    pub(super) fn plan_copies<'a>(&'a self, parts: &mut FrameParts<'a>, f: &mut CompositorFrame) {
        let mut skipped_copies: rustc_hash::FxHashSet<CopyId> = rustc_hash::FxHashSet::default();
        for c in &self.copy_log {
            if c.status != OpStatus::Executable
                || !matches!(c.kind, CopyKind::Copy | CopyKind::Copy2)
            {
                continue;
            }
            let dest_holds = self
                .nodes
                .get(&c.dest)
                .is_some_and(|n| matches!(n.layer.texture, TextureRef::Snapshot(x) if x == c.id));
            if !dest_holds {
                continue;
            }
            if self.copy_source_unresolvable(c) {
                let prev_has_pixels = matches!(
                    &c.dest_texture_before,
                    Some(TextureRef::Asset(_) | TextureRef::Snapshot(_) | TextureRef::Movie { .. })
                );
                if prev_has_pixels {
                    skipped_copies.insert(c.id);
                    if let Some(prev) = &c.dest_texture_before {
                        parts
                            .copy_overrides
                            .insert(c.dest.clone(), (c.id, prev.clone()));
                    }
                }
            }
        }

        for c in &self.copy_log {
            if matches!(c.kind, CopyKind::TexCopy | CopyKind::TexSsCopy) {
                continue;
            }
            if skipped_copies.contains(&c.id) {
                let source = match &c.source {
                    CopySource::Layer(id) | CopySource::Group(id) | CopySource::Screen(id) => {
                        id.display().to_string()
                    }
                };
                f.diagnostics.push(crate::error::FrameDiag::new(
                    error::code::COPY_SNAPSHOT_MISSING,
                    yu_diag::Severity::Verbose,
                    "CGACT",
                    format!(
                        "skipped non-materializable copy #{}: `{}` ← `{}`; target keeps its pixels",
                        c.id.0,
                        c.dest.display(),
                        source
                    ),
                ));
                continue;
            }

            let dest_holds = self
                .nodes
                .get(&c.dest)
                .is_some_and(|n| matches!(n.layer.texture, TextureRef::Snapshot(id) if id == c.id));
            let dest_live = match self.nodes.get(&c.dest) {
                Some(_) => dest_holds || parts.needed_snapshots.contains(&c.id),
                None => {
                    parts.needed_snapshots.contains(&c.id)
                        || parts.snapshot_layers.contains(&c.dest)
                }
            };
            if !dest_live {
                continue;
            }

            if dest_holds && self.baked_copies.borrow().contains(&c.id) {
                continue;
            }
            let source_live = match &c.source {
                CopySource::Layer(id) | CopySource::Group(id) => self.nodes.contains_key(id),

                CopySource::Screen(_) => true,
            };
            if c.status == OpStatus::Executable && !source_live && c.source_texture.is_none() {
                continue;
            }
            if c.status == OpStatus::Executable {
                self.pending_copies
                    .borrow_mut()
                    .insert(c.id, c.dest.clone());
            }

            match &c.source {
                CopySource::Layer(id) | CopySource::Group(id) => {
                    parts.copy_reads.insert(id.clone());
                }
                CopySource::Screen(_) => {}
            }
            parts.texture_ops.push((c.seq, Op::Copy(c.clone())));
        }
    }

    pub(super) fn plan_image_ops<'a>(&'a self, parts: &mut FrameParts<'a>) {
        let baked_flags: Vec<bool> = {
            let baked = self.baked_images.borrow();
            self.image_log
                .iter()
                .map(|i| {
                    let target = i.target.as_ref().unwrap_or(&i.source);

                    match self.nodes.get(target) {
                        Some(node) => baked.get(target).is_some_and(|(texture, alpha, seq)| {
                            *texture == node.layer.texture
                                && *alpha == node.layer.alpha
                                && i.seq <= *seq
                        }),
                        None => {
                            !parts.snapshot_layers.contains(target)
                                && !parts.needed_sources.contains(target)
                                && baked.get(target).is_some_and(|(_, _, seq)| i.seq <= *seq)
                        }
                    }
                })
                .collect()
        };
        let mut emit_flags: Vec<bool> = vec![false; self.image_log.len()];
        for (idx, i) in self.image_log.iter().enumerate().rev() {
            if baked_flags[idx] {
                continue;
            }
            let target = i.target.as_ref().unwrap_or(&i.source);
            if self
                .frame_old_copy_base(i)
                .is_some_and(|id| !parts.needed_snapshots.contains(&id))
                && !parts.snapshot_layers.contains(target)
            {
                continue;
            }

            let target_live = parts.snapshot_layers.contains(target)
                || parts.readers.contains(target)
                || parts.needed_sources.contains(target);
            let replayable = self.nodes.contains_key(&i.source) || i.source_texture.is_some();

            let base_ok = target_live
                || i.target_base.is_some()
                || (target == &i.source && i.source_texture.is_some());
            if replayable && base_ok && (target_live || parts.needed_sources.contains(target)) {
                emit_flags[idx] = true;
                parts.needed_sources.insert(i.source.clone());
                if let Some(source2) = &i.source2 {
                    parts.needed_sources.insert(source2.clone());
                }
            }
        }
        for (idx, i) in self.image_log.iter().enumerate() {
            let target = i.target.as_ref().unwrap_or(&i.source);

            if baked_flags[idx] {
                continue;
            }
            if emit_flags[idx] {
                let op = i.clone();
                if let Some(node) = self.nodes.get(target) {
                    self.pending_baked.borrow_mut().insert(
                        target.clone(),
                        (node.layer.texture.clone(), node.layer.alpha, op.seq),
                    );
                }
                parts.texture_ops.push((op.seq, Op::Image(op)));
            }
        }
    }

    pub(super) fn plan_screen_snapshot_copies<'a>(&'a self, parts: &mut FrameParts<'a>) {
        if self.screen_snapshots.is_empty() {
            return;
        }
        let emitted: rustc_hash::FxHashSet<CopyId> = parts
            .texture_ops
            .iter()
            .filter_map(|(_, op)| match op {
                Op::Copy(copy) => Some(copy.id),
                _ => None,
            })
            .collect();

        let by_id: std::collections::HashMap<CopyId, &CopyOp> =
            self.copy_log.iter().map(|copy| (copy.id, copy)).collect();
        for (id, snapshot) in &self.screen_snapshots {
            if snapshot.frame != self.frame || emitted.contains(id) {
                continue;
            }
            let Some(original) = by_id.get(id) else {
                continue;
            };
            let mut synthetic = (*original).clone();

            let mut name = format!("__copy_screen_snapshot_{}", id.0);
            while self.nodes.contains_key(name.as_bytes())
                || snapshot.layer_ids.contains(name.as_bytes())
            {
                name.push('_');
            }
            synthetic.dest = LayerId::new(name.into_bytes());
            parts.texture_ops.push((synthetic.seq, Op::Copy(synthetic)));
        }
    }
}
