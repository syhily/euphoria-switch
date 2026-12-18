use super::*;
impl GfxState {
    pub fn frame(&self) -> CompositorFrame {
        if let Some(overlay) = &self.movie_overlay {
            return self.movie_only_frame(overlay);
        }
        let mut f = CompositorFrame::new(self.frame, self.config.viewport);
        f.dx_mode = self.config.dx_mode;
        f.clear = self.config.clear;
        f.filter = self.config.filter;

        f.image_probe_order
            .clone_from(&self.config.image_probe_order);
        f.color_space = ColorSpace::GammaEncodedSrgb8;
        f.image_prefixes
            .extend(
                self.baked_images
                    .borrow()
                    .iter()
                    .filter_map(|(id, (texture, alpha, seq))| {
                        let layer = &self.nodes.get(id)?.layer;
                        (&layer.texture == texture && layer.alpha == *alpha)
                            .then(|| (id.clone(), *seq))
                    }),
            );

        let mut passes = Vec::new();

        let pin_snap_tex = self.snapshot_texture_ids();
        let baked_copies = self.baked_copies.borrow();
        let mut consumed_snapshots = rustc_hash::FxHashSet::default();
        let mut needed_snapshots = rustc_hash::FxHashSet::default();
        for node in self.nodes.values() {
            if let TextureRef::Snapshot(id) = node.layer.texture {
                needed_snapshots.insert(id);
                if self.screen_snapshots.contains_key(&id) && !baked_copies.contains(&id) {
                    consumed_snapshots.insert(id);
                }
            }
        }

        let old_copy_base = |op: &ImageOp| {
            let target = op.target.as_ref().unwrap_or(&op.source);
            if target != &op.source {
                return None;
            }
            let Some(TextureRef::Snapshot(id)) = &op.source_texture else {
                return None;
            };
            let layer = &self.nodes.get(target)?.layer;
            (layer.texture != TextureRef::Snapshot(*id)).then_some(*id)
        };
        needed_snapshots.extend(self.image_log.iter().filter_map(|i| {
            if old_copy_base(i).is_some() {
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
        needed_snapshots.extend(pin_snap_tex.iter().copied());

        let mut pending: Vec<CopyId> = needed_snapshots.iter().copied().collect();
        while let Some(id) = pending.pop() {
            let Ok(index) = self.copy_log.binary_search_by_key(&id, |c| c.id) else {
                continue;
            };
            let Some(TextureRef::Snapshot(parent)) = &self.copy_log[index].source_texture else {
                continue;
            };
            if needed_snapshots.insert(*parent) {
                pending.push(*parent);
            }
        }

        for copy in &self.copy_log {
            if let Some(TextureRef::Snapshot(id)) = &copy.source_texture {
                if (self.nodes.contains_key(&copy.dest) || needed_snapshots.contains(&copy.id))
                    && self.screen_snapshots.contains_key(id)
                    && !baked_copies.contains(id)
                {
                    consumed_snapshots.insert(*id);
                }
            }
        }
        let snapshot_layers: rustc_hash::FxHashSet<LayerId> = if consumed_snapshots.is_empty() {
            rustc_hash::FxHashSet::default()
        } else {
            consumed_snapshots
                .iter()
                .filter_map(|id| self.screen_snapshots.get(id))
                .flat_map(|snap| snap.layer_ids.iter().cloned())
                .collect()
        };

        let mut skipped_copies: rustc_hash::FxHashSet<CopyId> = rustc_hash::FxHashSet::default();
        let mut copy_overrides: rustc_hash::FxHashMap<LayerId, (CopyId, TextureRef)> =
            rustc_hash::FxHashMap::default();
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
                        copy_overrides.insert(c.dest.clone(), (c.id, prev.clone()));
                    }
                }
            }
        }

        let mut copy_reads: rustc_hash::FxHashSet<LayerId> = rustc_hash::FxHashSet::default();
        let mut texture_ops: Vec<(u64, Op)> = Vec::new();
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
                Some(_) => dest_holds || needed_snapshots.contains(&c.id),
                None => needed_snapshots.contains(&c.id) || snapshot_layers.contains(&c.dest),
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
                    copy_reads.insert(id.clone());
                }
                CopySource::Screen(_) => {}
            }
            texture_ops.push((c.seq, Op::Copy(c.clone())));
        }

        let mut needed_sources: rustc_hash::FxHashSet<LayerId> = copy_reads.clone();

        let text_layout_now = self.text_layout_now();
        let text_draws_now = self.text_draws_now();

        let mut read_groups: rustc_hash::FxHashSet<LayerId> = rustc_hash::FxHashSet::default();
        for copy in &self.copy_log {
            if copy.status != OpStatus::Executable {
                continue;
            }
            if let CopySource::Group(id) = &copy.source {
                if self.nodes.get(id).is_some_and(|n| n.layer.is_group()) {
                    read_groups.insert(id.clone());
                }
            }
        }
        for op in &self.image_log {
            if op.status != OpStatus::Executable {
                continue;
            }
            for source in std::iter::once(&op.source)
                .chain(op.source2.iter())
                .chain(op.source3.iter())
            {
                if self.nodes.get(source).is_some_and(|n| n.layer.is_group()) {
                    read_groups.insert(source.clone());
                }
            }
        }
        for id in &snapshot_layers {
            if self.nodes.get(id).is_some_and(|n| n.layer.is_group()) {
                read_groups.insert(id.clone());
            }
        }

        let mut window_roots: Vec<LayerId> = Vec::new();
        if self.windows.get(&0).is_none_or(|w| w.visible) {
            let main = self
                .windows
                .get(&0)
                .and_then(|w| w.layer_set.clone())
                .unwrap_or_else(|| self.config.main_layer_set.clone());
            window_roots.push(main);
        }
        for (no, window) in &self.windows {
            if *no == 0 || !window.visible {
                continue;
            }
            if let Some(set) = &window.layer_set {
                window_roots.push(set.clone());
            }
        }
        let mut probe = ProbeCache::default();
        let mut readers = self.collect_composited(&window_roots, &mut probe);
        readers.extend(copy_reads.iter().cloned());
        readers.extend(snapshot_layers.iter().cloned());
        for id in self.text_draws.keys() {
            readers.insert(id.clone());
        }
        if let Some(target) = text_layout_now.as_ref().and_then(|l| l.target.clone()) {
            readers.insert(target);
        }
        {
            let roots: Vec<LayerId> = read_groups.iter().cloned().collect();
            readers.extend(self.collect_composited(&roots, &mut probe));
        }

        let mut queue: Vec<LayerId> = readers.iter().cloned().collect();
        while let Some(id) = queue.pop() {
            let Some(node) = self.nodes.get(&id) else {
                continue;
            };
            let mut cross: Vec<LayerId> = Vec::new();
            if let Some(tid) = node.layer.transition.as_ref().and_then(|t| t.tid.as_ref()) {
                cross.push(tid.clone());
            }
            if let Some(mask) = &node.layer.mask {
                cross.push(mask.clone());
            }
            for other in cross {
                let is_group = self.nodes.get(&other).is_some_and(|n| n.layer.is_group());
                if readers.insert(other.clone()) {
                    queue.push(other.clone());
                }
                if is_group && read_groups.insert(other.clone()) {
                    let more = self.collect_composited(std::slice::from_ref(&other), &mut probe);
                    for id in more {
                        if readers.insert(id.clone()) {
                            queue.push(id);
                        }
                    }
                }
            }
        }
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
                            !snapshot_layers.contains(target)
                                && !needed_sources.contains(target)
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
            if old_copy_base(i).is_some_and(|id| !needed_snapshots.contains(&id))
                && !snapshot_layers.contains(target)
            {
                continue;
            }

            let target_live = snapshot_layers.contains(target)
                || readers.contains(target)
                || needed_sources.contains(target);
            let replayable = self.nodes.contains_key(&i.source) || i.source_texture.is_some();

            let base_ok = target_live
                || i.target_base.is_some()
                || (target == &i.source && i.source_texture.is_some());
            if replayable && base_ok && (target_live || needed_sources.contains(target)) {
                emit_flags[idx] = true;
                needed_sources.insert(i.source.clone());
                if let Some(source2) = &i.source2 {
                    needed_sources.insert(source2.clone());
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
                texture_ops.push((op.seq, Op::Image(op)));
            }
        }

        if !self.screen_snapshots.is_empty() {
            let emitted: rustc_hash::FxHashSet<CopyId> = texture_ops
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
                texture_ops.push((synthetic.seq, Op::Copy(synthetic)));
            }
        }

        texture_ops.sort_unstable_by_key(|(seq, _)| *seq);
        for (_, op) in texture_ops {
            let target = match &op {
                Op::Copy(c) => c.dest.clone(),
                Op::Image(i) => i.target.clone().unwrap_or_else(|| i.source.clone()),
                _ => unreachable!("texture ops are copy/image"),
            };
            passes.push(Pass {
                target: PassTarget::Texture(target),
                ops: vec![op],
                clear: None,
            });
        }

        let mut emitted_groups = rustc_hash::FxHashSet::default();

        let produced = self.surface_producers();

        self.build_group_passes(&mut passes, &mut emitted_groups, &produced, &mut probe);

        let mut screen_ops = Vec::new();
        if self.windows.get(&0).is_none_or(|w| w.visible) {
            let main = self
                .windows
                .get(&0)
                .and_then(|w| w.layer_set.as_ref())
                .unwrap_or(&self.config.main_layer_set);
            if self.nodes.get(main).is_some_and(|n| n.layer.is_group()) {
                self.emit_children_ops(
                    main,
                    &mut screen_ops,
                    &emitted_groups,
                    &produced,
                    &mut probe,
                );
            } else {
                self.emit_node_ops(
                    main,
                    &mut screen_ops,
                    &emitted_groups,
                    &produced,
                    &mut probe,
                );
            }
        }

        let subtitle_layer = self.subtitle_overlay.as_ref().map(Self::subtitle_layer_arc);
        if let Some(sub_layer) = &subtitle_layer {
            screen_ops.push(Op::Layer(Arc::clone(sub_layer)));
        }
        passes.push(Pass {
            target: PassTarget::Screen,
            ops: screen_ops,
            clear: Some(self.config.clear),
        });

        f.passes = passes;

        let mut active_ids = readers;
        for pass in &f.passes {
            if let PassTarget::Offscreen(id) = &pass.target {
                active_ids.insert(id.clone());
            }
            for op in &pass.ops {
                Self::for_each_op_layer(op, |id| {
                    active_ids.insert(id.clone());
                });
            }
        }
        for draw in text_draws_now.iter() {
            active_ids.insert(draw.target.clone());
        }
        if let Some(target) = text_layout_now.as_ref().and_then(|l| l.target.clone()) {
            active_ids.insert(target);
        }
        active_ids.insert(self.current_text.clone());

        let mut pending: Vec<LayerId> = active_ids.iter().cloned().collect();
        while let Some(id) = pending.pop() {
            let Some(parent) = self.nodes.get(&id).and_then(|n| n.parent.clone()) else {
                continue;
            };
            if active_ids.insert(parent.clone()) {
                pending.push(parent);
            }
        }

        {
            let mut cache = self.windows_cache.borrow_mut();
            if cache
                .as_ref()
                .is_none_or(|(rev, _)| *rev != self.windows_rev)
            {
                let view: Vec<WindowState> = self.windows.values().cloned().collect();
                *cache = Some((self.windows_rev, view));
            }
            f.windows.clone_from(
                &cache
                    .as_ref()
                    .expect("the window projection cache was already filled per generation above")
                    .1,
            );
        }

        let mut order = self.frame_order.borrow_mut();
        let ordered = order.get_or_insert_with(|| {
            let mut keys: Vec<_> = self
                .nodes
                .values()
                .filter(|node| !node.hidden_leaf())
                .map(|n| (n.layer.z, n.layer.seq, n.layer.id.clone()))
                .collect();
            keys.sort_unstable();
            keys.into_iter().map(|(_, _, id)| id).collect()
        });
        let project = |node: &Node| {
            let mut layer = Arc::clone(&node.layer);
            if let Some((skip_id, prev)) = copy_overrides.get(&layer.id) {
                if matches!(&layer.texture, TextureRef::Snapshot(x) if x == skip_id) {
                    Arc::make_mut(&mut layer).texture = prev.clone();
                }
            }
            layer
        };
        f.layers = ordered.iter().map(|id| project(&self.nodes[id])).collect();
        let baked = self.baked_images.borrow();
        let copies = self.baked_copies.borrow();
        let mut extra = rustc_hash::FxHashSet::default();
        for id in active_ids.iter().chain(baked.keys()).chain(
            self.copy_log
                .iter()
                .filter(|c| copies.contains(&c.id))
                .map(|c| &c.dest),
        ) {
            if let Some(node) = self.nodes.get(id) {
                if node.hidden_leaf() && extra.insert(id) {
                    f.layers.push(project(node));
                }
            }
        }
        if let Some(sub_layer) = subtitle_layer {
            f.layers.push(sub_layer);
        }
        if f.layers.len() != ordered.len() {
            f.layers
                .sort_unstable_by(|a, b| (a.z, a.seq, &a.id).cmp(&(b.z, b.seq, &b.id)));
        }
        drop(order);
        f.active_layers = Some(
            f.layers
                .iter()
                .filter(|layer| active_ids.contains(&layer.id))
                .cloned()
                .collect(),
        );
        f.text = self
            .text_pending
            .as_ref()
            .filter(|b| !b.bytes.is_empty())
            .map(|b| {
                vec![TextRun {
                    id: self.current_text.clone(),
                    bytes: b.bytes.clone(),
                    flags: b.flags.clone(),
                    style: b.style.clone(),
                    origin: Some((0, 0)),
                    atlas: None,
                    frame: b.frame,
                }]
            })
            .unwrap_or_default();

        f.text_layout = text_layout_now;
        f.text_draws = text_draws_now;
        f.text_revisions = self.text_revisions_now();

        {
            let mut cache = self.diags_cache.borrow_mut();
            if cache.as_ref().is_none_or(|(rev, _)| *rev != self.diags_rev) {
                let view: Vec<error::FrameDiag> = {
                    let mut view: Vec<error::FrameDiag> = self.diags.values().cloned().collect();
                    view.sort_by(|a, b| {
                        (&a.code, &a.command, &a.detail).cmp(&(&b.code, &b.command, &b.detail))
                    });
                    view
                };
                *cache = Some((self.diags_rev, view));
            }
            f.diagnostics.clone_from(
                &cache
                    .as_ref()
                    .expect(
                        "the diagnostic projection cache was already filled per generation above",
                    )
                    .1,
            );
        }

        let mut extra_diags = false;
        for (id, texts) in &self.text_draws {
            let images = texts
                .draws
                .iter()
                .filter(|draw| draw.image.is_some())
                .count();
            if images > 0 {
                extra_diags = true;
                f.diagnostics.push(crate::error::FrameDiag::new(
                    "gfx.text.image_draws",
                    yu_diag::Severity::Verbose,
                    "CGACT",
                    format!(
                        "text layer {} carries {} image glyphs (of {} total)",
                        id.display(),
                        images,
                        texts.draws.len()
                    ),
                ));
            }
        }

        if extra_diags {
            f.diagnostics.sort_by(|a, b| {
                (&a.code, &a.command, &a.detail).cmp(&(&b.code, &b.command, &b.detail))
            });
        }
        f.frozen_pixels.extend(
            self.frozen_pixels
                .iter()
                .map(|(&id, version)| (id, version.surface.clone())),
        );
        f.screen_snapshots = self.screen_snapshots.clone();

        self.last_screen_key
            .set(Some(self.cached_screen_contract_key()));
        f
    }
}
