use super::*;

impl GfxState {
    pub(super) fn collect_active_layers<'a>(
        &'a self,
        parts: &mut FrameParts<'a>,
        f: &CompositorFrame,
    ) {
        let mut active_ids = std::mem::take(&mut parts.readers);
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
        for draw in parts.text_draws.iter() {
            active_ids.insert(draw.target.clone());
        }
        if let Some(target) = parts.text_layout.as_ref().and_then(|l| l.target.clone()) {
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
        parts.active_ids = active_ids;
    }

    pub(super) fn project_layers<'a>(
        &'a self,
        parts: &mut FrameParts<'a>,
        f: &mut CompositorFrame,
    ) {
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
            if let Some((skip_id, prev)) = parts.copy_overrides.get(&layer.id) {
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
        for id in parts.active_ids.iter().chain(baked.keys()).chain(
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
        if let Some(sub_layer) = parts.subtitle_layer.take() {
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
                .filter(|layer| parts.active_ids.contains(&layer.id))
                .cloned()
                .collect(),
        );
    }

    pub(super) fn project_text(&self, parts: &FrameParts<'_>, f: &mut CompositorFrame) {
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

        f.text_layout = parts.text_layout.clone();
        f.text_draws = Arc::clone(&parts.text_draws);
        f.text_revisions = self.text_revisions_now();
    }

    pub(super) fn project_diagnostics(&self, f: &mut CompositorFrame) {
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
    }
}
