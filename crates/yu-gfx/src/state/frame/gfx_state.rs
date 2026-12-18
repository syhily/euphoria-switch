use super::*;
impl GfxState {
    pub(crate) fn surface_has_pending_draws(&self, id: &LayerId) -> bool {
        self.image_target_counts.contains_key(id)
            || self.baked_images.borrow().contains_key(id)
            || self.text_draws.get(id).is_some_and(|t| !t.draws.is_empty())
            || self.text_surface.layer.as_ref() == Some(id) && !self.text_surface.glyphs.is_empty()
    }

    #[must_use]
    pub fn logical_layer_count(&self) -> usize {
        self.nodes.len()
    }

    #[must_use]
    pub fn path_intern_stats(&self) -> (u64, u64, usize) {
        self.path_interner.stats()
    }

    #[must_use]
    pub fn hidden_leaf_count(&self) -> usize {
        self.nodes
            .values()
            .filter(|node| node.hidden_leaf())
            .count()
    }

    pub(crate) fn retry_deferred_image_ops(&mut self) {
        let touches = |op: &ImageOp| {
            let mut reads = vec![op.source.clone()];
            reads.extend(op.source2.iter().cloned());
            reads.extend(op.source3.iter().cloned());
            let writes = vec![op.target.clone().unwrap_or_else(|| op.source.clone())];
            (reads, writes)
        };
        let overlaps = |a: &(Vec<LayerId>, Vec<LayerId>), b: (Vec<LayerId>, Vec<LayerId>)| {
            a.0.iter()
                .chain(&a.1)
                .any(|layer| b.0.contains(layer) || b.1.contains(layer))
        };

        let mut blocked: Vec<(Vec<LayerId>, Vec<LayerId>)> = Vec::new();
        let mut index = 0;
        while index < self.image_log.len() {
            let op = self.image_log[index].clone();
            let retryable = op.status == OpStatus::Executable
                && self.nodes.contains_key(&op.source)
                && op
                    .target
                    .as_ref()
                    .is_none_or(|t| self.nodes.contains_key(t));
            if !retryable {
                index += 1;
                continue;
            }
            let layers = touches(&op);
            if blocked
                .iter()
                .any(|earlier| overlaps(earlier, touches(&op)))
            {
                blocked.push(layers);
                index += 1;
                continue;
            }
            let target = op.target.clone().unwrap_or_else(|| op.source.clone());
            let mut later: Vec<ImageOp> = Vec::new();
            let mut position = index + 1;
            while position < self.image_log.len() {
                let candidate = touches(&self.image_log[position]);
                if overlaps(&layers, candidate) {
                    let deferred = self.image_log.remove(position);
                    self.index_forget_image(&deferred);
                    later.push(deferred);
                } else {
                    position += 1;
                }
            }
            let removed = self.image_log.remove(index);
            self.index_forget_image(&removed);
            let max_seq = self.image_log.iter().map(|op| op.seq).max().unwrap_or(0);

            let baked = self.baked_images.borrow_mut().remove(&target);
            self.cgact_image(
                "CGACT",
                op.action,
                &op.source,
                op.target.clone(),
                op.set.clone(),
                op.set2.clone(),
                op.set_str.clone(),
                op.sx,
                op.sy,
                op.x,
                op.y,
                op.x2,
                op.y2,
                op.region_from_fixed,
            );
            let mut requeued = false;
            while self.image_log.last().is_some_and(|op| op.seq > max_seq) {
                let requeued_op = self.image_log.pop().expect("re-queued operation");
                self.index_forget_image(&requeued_op);
                requeued = true;
            }
            if requeued {
                self.baked_images
                    .borrow_mut()
                    .extend(baked.map(|entry| (target, entry)));
                later.push(removed);
                blocked.push(layers);
            }
            later.sort_by_key(|op| op.seq);
            for deferred in later {
                let position = self.image_log[index..]
                    .iter()
                    .position(|next| next.seq > deferred.seq)
                    .map_or(self.image_log.len(), |at| index + at);
                self.image_log.insert(position, deferred);
                let restored = self.image_log[position].clone();
                self.index_note_image(&restored);
            }
        }
    }

    pub(crate) fn compact_baked_image_log(&mut self) {
        const COMPACT_MIN: usize = 4_096;
        if self.image_log.len() < COMPACT_MIN || self.frame % 60 != 0 {
            return;
        }
        let protected: rustc_hash::FxHashSet<LayerId> = self
            .nodes
            .values()
            .filter_map(|n| n.layer.transition.as_ref().and_then(|t| t.tid.clone()))
            .collect();
        let baked: rustc_hash::FxHashMap<LayerId, (TextureRef, i16, u64)> = self
            .baked_images
            .borrow()
            .iter()
            .map(|(id, (tex, alpha, seq))| (id.clone(), (tex.clone(), *alpha, *seq)))
            .collect();
        let mut log = std::mem::take(&mut self.image_log);
        let before = log.len();
        log.retain(|op| {
            let target = op.target.as_ref().unwrap_or(&op.source);

            let Some(node) = self.nodes.get(target) else {
                return true;
            };
            if protected.contains(target) {
                return true;
            }
            !baked.get(target).is_some_and(|(tex, alpha, seq)| {
                *tex == node.layer.texture && *alpha == node.layer.alpha && op.seq <= *seq
            })
        });
        self.image_log = log;
        if self.image_log.len() != before {
            self.rebuild_log_indices();
        }
    }

    pub fn commit_baked(&self, failed_targets: &[Vec<u8>]) {
        let pending = std::mem::take(&mut *self.pending_baked.borrow_mut());
        let pending_copies = std::mem::take(&mut *self.pending_copies.borrow_mut());
        if pending.is_empty() && pending_copies.is_empty() {
            return;
        }
        let failed: BTreeSet<&[u8]> = failed_targets.iter().map(Vec::as_slice).collect();
        {
            let mut baked = self.baked_images.borrow_mut();
            for (target, entry) in pending {
                if failed.contains(target.as_bytes()) {
                    continue;
                }
                baked.insert(target, entry);
            }
        }
        {
            let mut baked = self.baked_copies.borrow_mut();
            for (id, dest) in pending_copies {
                if failed.contains(dest.as_bytes()) {
                    continue;
                }
                baked.insert(id);
            }
        }
    }

    pub fn discard_baked(&self) {
        self.pending_baked.borrow_mut().clear();
        self.pending_copies.borrow_mut().clear();
    }

    pub fn child_order(&self, node: &Node) -> std::rc::Rc<[LayerId]> {
        if let Some(hit) = node.order.borrow().as_ref() {
            return std::rc::Rc::clone(hit);
        }
        let sorted = self.build_order(&node.children);
        *node.order.borrow_mut() = Some(std::rc::Rc::clone(&sorted));
        sorted
    }

    pub fn sorted_children<'a>(
        &'a self,
        parent: Option<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) -> std::rc::Rc<[&'a LayerId]> {
        if let Some(hit) = cache.sorted.get(&parent) {
            return std::rc::Rc::clone(hit);
        }
        let sorted: std::rc::Rc<[&'a LayerId]> = if let Some(parent) = parent {
            self.nodes
                .get(parent)
                .map(|node| {
                    self.child_order(node)
                        .iter()
                        .map(|id| &self.nodes[id].layer.id)
                        .collect()
                })
                .unwrap_or_default()
        } else {
            let mut roots: Vec<_> = self
                .roots
                .iter()
                .filter_map(|id| self.nodes.get(id))
                .filter(|node| !node.hidden_leaf())
                .map(|node| (node.layer.z, node.layer.seq, &node.layer.id))
                .collect();
            roots.sort_unstable();
            roots.into_iter().map(|(_, _, id)| id).collect()
        };
        cache.sorted.insert(parent, std::rc::Rc::clone(&sorted));
        sorted
    }

    pub(crate) fn build_order(
        &self,
        children: &rustc_hash::FxHashSet<LayerId>,
    ) -> std::rc::Rc<[LayerId]> {
        let mut keyed: Vec<(i64, u64, LayerId)> = children
            .iter()
            .filter_map(|id| {
                let node = self.nodes.get(id)?;
                if node.hidden_leaf() {
                    return None;
                }
                Some((node.layer.z, node.layer.seq, id.clone()))
            })
            .collect();

        keyed.sort_unstable();
        keyed
            .into_iter()
            .map(|(_, _, id)| id)
            .collect::<Vec<_>>()
            .into()
    }

    pub(crate) fn has_later_same_z_sibling(&self, id: &LayerId, z: i64) -> bool {
        let Some(node) = self.nodes.get(id) else {
            return false;
        };
        let seq = node.layer.seq;
        let siblings = match node.parent.as_ref().and_then(|p| self.nodes.get(p)) {
            Some(parent) => &parent.children,
            None => &self.roots,
        };
        siblings.iter().any(|sib_id| {
            sib_id != id
                && self
                    .nodes
                    .get(sib_id)
                    .is_some_and(|sib| sib.layer.z == z && sib.layer.seq > seq)
        })
    }

    pub(crate) fn reinsert_z_tail(&mut self, id: &LayerId, prev_z: i64, new_z: i64) -> bool {
        if new_z == prev_z && !self.has_later_same_z_sibling(id, new_z) {
            return false;
        }
        let seq = self.next_seq();
        if let Some(node) = self.nodes.get_mut(id) {
            Arc::make_mut(&mut node.layer).seq = seq;
            return true;
        }
        false
    }

    pub fn invalidate_order(&self, id: &LayerId) {
        self.frame_order.borrow_mut().take();
        let Some(parent) = self.nodes.get(id).and_then(|n| n.parent.as_ref()) else {
            return;
        };
        if let Some(p) = self.nodes.get(parent) {
            *p.order.borrow_mut() = None;
        }
    }

    pub(crate) fn build_group_passes<'a>(
        &'a self,
        out: &mut Vec<Pass>,
        emitted: &mut rustc_hash::FxHashSet<&'a LayerId>,
        produced: &rustc_hash::FxHashSet<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) {
        let mut order: Vec<&'a LayerId> = Vec::new();
        let mut stack: Vec<(&'a LayerId, bool)> = self
            .sorted_children(None, cache)
            .iter()
            .rev()
            .map(|&id| (id, false))
            .collect();
        while let Some((id, expanded)) = stack.pop() {
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            if expanded {
                if node.layer.is_group() {
                    order.push(id);
                }
                continue;
            }
            if node.layer.is_group() {
                stack.push((id, true));
            }
            if node.children.is_empty() {
                continue;
            }
            for &child in self.sorted_children(Some(id), cache).iter().rev() {
                stack.push((child, false));
            }
        }

        let main = self
            .windows
            .get(&0)
            .and_then(|w| w.layer_set.as_ref())
            .unwrap_or(&self.config.main_layer_set);
        for id in order {
            if id == main {
                continue;
            }

            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            let size = self.set_canvas_size(id, &node.layer);
            if size.width == 0 || size.height == 0 {
                continue;
            }
            let mut ops = Vec::new();
            self.emit_children_ops(id, &mut ops, emitted, produced, cache);
            if ops.is_empty() && !(node.layer.visible && node.layer.alpha > 0) {
                continue;
            }
            out.push(Pass {
                target: PassTarget::Offscreen(id.clone()),
                ops,
                clear: Some(Clear::explicit([0, 0, 0, 0])),
            });
            emitted.insert(id);
        }
    }

    pub(crate) fn emit_node_ops<'a>(
        &'a self,
        id: &'a LayerId,
        out: &mut Vec<Op>,
        emitted: &rustc_hash::FxHashSet<&'a LayerId>,
        produced: &rustc_hash::FxHashSet<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) {
        let Some(node) = self.nodes.get(id) else {
            return;
        };
        if node.layer.is_group() {
            if node.layer.visible && emitted.contains(id) {
                if let Some(op) = self.group_transition_op(id, &node.layer, cache) {
                    out.push(op);
                } else {
                    out.push(Op::Group(crate::group::GroupDraw {
                        layer: Arc::clone(&node.layer),
                        offscreen: id.clone(),
                    }));
                }
            }
            return;
        }
        self.emit_image_subtree(id, out, emitted, produced, cache);
    }

    pub(crate) fn emit_children_ops<'a>(
        &'a self,
        parent: &'a LayerId,
        out: &mut Vec<Op>,
        emitted: &rustc_hash::FxHashSet<&'a LayerId>,
        produced: &rustc_hash::FxHashSet<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) {
        for &child in self.sorted_children(Some(parent), cache).iter() {
            self.emit_node_ops(child, out, emitted, produced, cache);
        }
    }

    pub(crate) fn collect_composited(
        &self,
        roots: &[LayerId],
        _cache: &mut ProbeCache,
    ) -> rustc_hash::FxHashSet<LayerId> {
        let mut out = rustc_hash::FxHashSet::default();
        let mut stack: Vec<(LayerId, bool)> = roots.iter().cloned().map(|id| (id, true)).collect();
        while let Some((id, is_root)) = stack.pop() {
            let Some(node) = self.nodes.get(&id) else {
                continue;
            };
            let keep = if node.layer.is_group() {
                is_root || node.layer.visible
            } else {
                node.layer.visible && node.layer.alpha > 0
            };
            if !node.children.is_empty() {
                for child in self.child_order(node).iter() {
                    stack.push((child.clone(), false));
                }
            }
            if keep {
                out.insert(id);
            }
        }
        out
    }

    pub(crate) fn for_each_op_layer<'a>(op: &'a Op, mut f: impl FnMut(&'a LayerId)) {
        match op {
            Op::Layer(layer) => {
                f(&layer.id);
                if let Some(mask) = &layer.mask {
                    f(mask);
                }
            }
            Op::Group(group) => {
                f(&group.layer.id);
                f(&group.offscreen);
                if let Some(mask) = &group.layer.mask {
                    f(mask);
                }
            }
            Op::Transition(t) => {
                f(&t.layer.id);
                if let Some(id) = &t.from_layer {
                    f(id);
                }
                if let Some(id) = t.tid.as_ref() {
                    f(id);
                }
                if let Some(id) = &t.to_layer {
                    f(id);
                }
                if let Some(mask) = &t.layer.mask {
                    f(mask);
                }
            }
            Op::Mask(m) => {
                f(&m.layer.id);
                f(&m.mask);
            }
            Op::Copy(c) => {
                f(&c.dest);
                match &c.source {
                    CopySource::Layer(id) | CopySource::Group(id) | CopySource::Screen(id) => f(id),
                }
            }
            Op::Image(i) => {
                f(&i.source);
                if let Some(id) = &i.source2 {
                    f(id);
                }
                if let Some(id) = &i.source3 {
                    f(id);
                }
                if let Some(target) = &i.target {
                    f(target);
                }
            }
        }
    }

    pub(crate) fn surface_producers(&self) -> rustc_hash::FxHashSet<&LayerId> {
        let mut produced = rustc_hash::FxHashSet::default();
        for image in &self.image_log {
            if image.status == OpStatus::Executable {
                produced.insert(image.target.as_ref().unwrap_or(&image.source));
            }
        }
        for copy in &self.copy_log {
            if copy.status == OpStatus::Executable {
                produced.insert(&copy.dest);
            }
        }
        produced
    }

    pub(crate) fn emit_image_subtree<'a>(
        &'a self,
        id: &'a LayerId,
        out: &mut Vec<Op>,
        emitted: &rustc_hash::FxHashSet<&'a LayerId>,
        produced: &rustc_hash::FxHashSet<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) {
        enum Frame<'a> {
            Enter(&'a LayerId),
            Group(&'a LayerId),
            Emit(&'a LayerId),
        }
        let mut stack = vec![Frame::Enter(id)];
        while let Some(frame) = stack.pop() {
            match frame {
                Frame::Enter(id) => {
                    let Some(_node) = self.nodes.get(id) else {
                        continue;
                    };
                    stack.push(Frame::Emit(id));
                    for &child in self.sorted_children(Some(id), cache).iter().rev() {
                        if self.nodes.get(child).is_some_and(|n| n.layer.is_group()) {
                            stack.push(Frame::Group(child));
                        } else {
                            stack.push(Frame::Enter(child));
                        }
                    }
                }
                Frame::Group(id) => {
                    let Some(node) = self.nodes.get(id) else {
                        continue;
                    };
                    if node.layer.visible && emitted.contains(id) {
                        if let Some(op) = self.group_transition_op(id, &node.layer, cache) {
                            out.push(op);
                        } else {
                            out.push(Op::Group(crate::group::GroupDraw {
                                layer: Arc::clone(&node.layer),
                                offscreen: id.clone(),
                            }));
                        }
                    }
                }
                Frame::Emit(id) => {
                    let Some(node) = self.nodes.get(id) else {
                        continue;
                    };

                    let has_surface =
                        !matches!(node.layer.texture, TextureRef::None) || produced.contains(id);
                    if node.layer.visible && has_surface && node.layer.alpha > 0 {
                        out.push(self.op_for_layer(&node.layer, cache));
                    }
                }
            }
        }
    }

    pub(crate) fn op_for_layer<'a>(
        &'a self,
        layer: &'a Arc<Layer>,
        cache: &mut ProbeCache<'a>,
    ) -> Op {
        if !layer.parts.is_empty() {
            let mut l = Arc::clone(layer);
            Arc::make_mut(&mut l)
                .set_texture_status(LayerStatus::Unimplemented("gfx.parts.unsupported"));
            return Op::Layer(l);
        }

        if let Some(t) = &layer.transition {
            if let (Some(fade), Some(tid)) = (t.fade_value(), t.tid.as_ref()) {
                let from = layer.texture.clone();
                let to = self.transition_pair(tid, cache);
                if let Some(to) = to {
                    let mut l = Arc::clone(layer);
                    Arc::make_mut(&mut l).set_texture_status(LayerStatus::Executable);

                    let to_base = self.transition_mask_base(tid, cache);

                    let mask_transform = if to_base.is_some() {
                        self.transition_mask_transform(tid, cache)
                    } else {
                        MaskTransform::default()
                    };
                    return Op::Transition(TransitionDraw {
                        from,
                        to: Some(to),
                        to_base,
                        fade,
                        t: t.t,
                        ta: t.ta,
                        tid: t.tid.clone(),
                        from_layer: Some(layer.id.clone()),
                        to_layer: Some(tid.clone()),
                        mask_transform,
                        layer: l,
                    });
                }
            }
        }

        Op::Layer(Arc::clone(layer))
    }
}
