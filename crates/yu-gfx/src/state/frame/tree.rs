use crate::frame::Clear;
use crate::layer::LayerId;
use crate::layer::TextureRef;
use crate::op::Op;
use crate::pass::Pass;
use crate::pass::PassTarget;
use crate::state::GfxState;
use crate::state::Node;
use crate::state::frame::ProbeCache;

#[derive(Default)]
pub(in crate::state) struct FrameTreeScratch {
    parents: Vec<u32>,
    spans: Vec<(u32, u32)>,
    pool: Vec<usize>,
    postorder: Vec<usize>,
}

pub(in crate::state) struct FrameTree<'a, 's> {
    state: &'a GfxState,
    entries: Vec<&'a Node>,
    keys: Vec<&'a LayerId>,
    by_id: rustc_hash::FxHashMap<&'a LayerId, usize>,
    spans: &'s [(u32, u32)],
    pool: &'s [usize],
    postorder: &'s [usize],
}

impl<'a, 's> FrameTree<'a, 's> {
    pub(in crate::state) fn build(state: &'a GfxState, scratch: &'s mut FrameTreeScratch) -> Self {
        let mut sortable: Vec<(i64, u64, &'a LayerId, &'a Node)> = state
            .nodes
            .iter()
            .map(|(id, n)| (n.layer.z, n.layer.seq, id, n))
            .collect();
        sortable.sort_unstable_by_key(|e| (e.0, e.1));
        let mut keys: Vec<&'a LayerId> = Vec::with_capacity(sortable.len());
        let mut entries: Vec<&'a Node> = Vec::with_capacity(sortable.len());
        let mut by_id: rustc_hash::FxHashMap<&'a LayerId, usize> =
            rustc_hash::FxHashMap::with_capacity_and_hasher(sortable.len(), Default::default());
        for (i, (_, _, id, node)) in sortable.into_iter().enumerate() {
            keys.push(id);
            entries.push(node);
            by_id.insert(id, i);
        }
        let count = entries.len();
        scratch.parents.clear();
        scratch.parents.resize(count, u32::MAX);
        for (i, node) in entries.iter().enumerate() {
            for child_id in node.children.iter() {
                if let Some(&c_idx) = by_id.get(child_id)
                    && c_idx != i
                {
                    scratch.parents[c_idx] = i as u32;
                }
            }
        }

        scratch.spans.clear();
        scratch.spans.resize(count + 1, (0, 0));
        for (i, node) in entries.iter().enumerate() {
            if node.hidden_leaf() {
                continue;
            }
            let p_idx = scratch.parents[i];
            let slot = if p_idx != u32::MAX { p_idx as usize } else { count };
            scratch.spans[slot].1 += 1;
        }

        let mut offset = 0u32;
        for span in scratch.spans[..count].iter_mut() {
            let len = span.1;
            span.0 = offset;
            span.1 = 0;
            offset += len;
        }
        let root_start = offset;
        let root_count = scratch.spans[count].1;
        scratch.spans[count] = (root_start, root_count);
        for span in scratch.spans[..count].iter_mut() {
            span.1 = 0;
        }
        let root_total = root_count;
        scratch.pool.clear();
        scratch.pool.resize((root_start + root_total) as usize, 0);
        let mut root_written = 0u32;
        for (i, node) in entries.iter().enumerate() {
            if node.hidden_leaf() {
                continue;
            }
            let pos = if scratch.parents[i] != u32::MAX {
                let span = &mut scratch.spans[scratch.parents[i] as usize];
                let pos = (span.0 + span.1) as usize;
                span.1 += 1;
                pos
            } else {
                let pos = (root_start + root_written) as usize;
                root_written += 1;
                pos
            };
            scratch.pool[pos] = i;
        }

        scratch.postorder.clear();
        let needs_visit = |i: usize| entries[i].layer.is_group() || scratch.spans[i].1 != 0;
        let mut stack: Vec<(usize, bool)> = (0..root_count)
            .rev()
            .map(|k| scratch.pool[(root_start + k) as usize])
            .filter(|&i| needs_visit(i))
            .map(|i| (i, false))
            .collect();
        while let Some((i, expanded)) = stack.pop() {
            if expanded {
                if entries[i].layer.is_group() {
                    scratch.postorder.push(i);
                }
                continue;
            }
            if entries[i].layer.is_group() {
                stack.push((i, true));
            }
            let (start, len) = scratch.spans[i];
            for k in (0..len).rev() {
                let child = scratch.pool[(start + k) as usize];
                if needs_visit(child) {
                    stack.push((child, false));
                }
            }
        }

        let FrameTreeScratch {
            spans, pool, postorder, ..
        } = scratch;
        Self {
            state,
            entries,
            keys,
            by_id,
            spans: &spans[..count],
            pool,
            postorder,
        }
    }

    pub(in crate::state) fn index_of(&self, id: &LayerId) -> Option<usize> {
        self.by_id.get(id).copied()
    }

    pub(in crate::state) fn node_at(&self, i: usize) -> &'a Node {
        self.entries[i]
    }

    fn kids(&self, i: usize) -> &[usize] {
        let (start, len) = self.spans[i];
        &self.pool[start as usize..(start + len) as usize]
    }

    pub(in crate::state) fn build_group_passes(
        &self,
        out: &mut Vec<Pass>,
        emitted: &mut Vec<bool>,
        produced: &rustc_hash::FxHashSet<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) {
        emitted.clear();
        emitted.resize(self.entries.len(), false);
        let main = self
            .state
            .windows
            .get(&0)
            .and_then(|w| w.layer_set.as_ref())
            .unwrap_or(&self.state.config.main_layer_set);
        for &i in self.postorder {
            let id = self.keys[i];
            if id == main {
                continue;
            }
            let layer = &self.entries[i].layer;
            let size = self.state.set_canvas_size(id, layer);
            if size.width == 0 || size.height == 0 {
                continue;
            }
            let mut ops = Vec::new();
            self.emit_children_ops(i, &mut ops, emitted, produced, cache);
            if ops.is_empty() && !(layer.visible && layer.alpha > 0) {
                continue;
            }
            out.push(Pass {
                target: PassTarget::Offscreen(id.clone()),
                ops,
                clear: Some(Clear::explicit([0, 0, 0, 0])),
            });
            emitted[i] = true;
        }
    }

    fn emit_group(&self, i: usize, out: &mut Vec<Op>, emitted: &[bool], cache: &mut ProbeCache<'a>) {
        let id = self.keys[i];
        let layer = &self.entries[i].layer;
        if layer.visible && emitted.get(i).copied().unwrap_or(false) && !GfxState::transition_skips_layer(layer) {
            if let Some(op) = self.state.group_transition_op(id, layer, cache) {
                out.push(op);
            } else {
                out.push(Op::Group(crate::op::GroupDraw {
                    layer: std::rc::Rc::clone(layer),
                    offscreen: id.clone(),
                }));
            }
        }
    }

    pub(in crate::state) fn emit_node_ops(
        &self,
        i: usize,
        out: &mut Vec<Op>,
        emitted: &[bool],
        produced: &rustc_hash::FxHashSet<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) {
        let node = self.entries[i];
        if node.layer.is_group() {
            self.emit_group(i, out, emitted, cache);
            return;
        }
        if self.kids(i).is_empty() {
            self.emit_image_layer(i, out, produced, cache);
            return;
        }
        self.emit_image_subtree(i, out, emitted, produced, cache);
    }

    pub(in crate::state) fn emit_children_ops(
        &self,
        i: usize,
        out: &mut Vec<Op>,
        emitted: &[bool],
        produced: &rustc_hash::FxHashSet<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) {
        for &c in self.kids(i) {
            self.emit_node_ops(c, out, emitted, produced, cache);
        }
    }

    fn emit_image_subtree(
        &self,
        i: usize,
        out: &mut Vec<Op>,
        emitted: &[bool],
        produced: &rustc_hash::FxHashSet<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) {
        enum Frame {
            Enter(usize),
            Group(usize),
            Emit(usize),
        }
        let mut stack = vec![Frame::Enter(i)];
        while let Some(frame) = stack.pop() {
            match frame {
                Frame::Enter(idx) => {
                    stack.push(Frame::Emit(idx));
                    for &c in self.kids(idx).iter().rev() {
                        if self.entries[c].layer.is_group() {
                            stack.push(Frame::Group(c));
                        } else {
                            stack.push(Frame::Enter(c));
                        }
                    }
                }
                Frame::Group(idx) => {
                    self.emit_group(idx, out, emitted, cache);
                }
                Frame::Emit(idx) => self.emit_image_layer(idx, out, produced, cache),
            }
        }
    }

    fn emit_image_layer(
        &self,
        i: usize,
        out: &mut Vec<Op>,
        produced: &rustc_hash::FxHashSet<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) {
        let id = self.keys[i];
        let layer = &self.entries[i].layer;
        let has_surface = !matches!(layer.texture, TextureRef::None) || produced.contains(id);
        if layer.visible && has_surface && layer.alpha > 0 && !GfxState::transition_skips_layer(layer) {
            out.push(self.state.op_for_layer(layer, cache));
        }
    }
}
