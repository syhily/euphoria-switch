use crate::frame::Clear;
use crate::layer::LayerId;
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
        let entries: Vec<(&'a LayerId, &'a Node)> = state.nodes.iter().collect();
        let mut order_keys: Vec<(i64, u64, u32)> = entries
            .iter()
            .enumerate()
            .map(|(i, (_, n))| (n.layer.z, n.layer.seq, i as u32))
            .collect();
        order_keys.sort_unstable();
        let ordered: Vec<(&'a LayerId, &'a Node)> = order_keys.iter().map(|&(_, _, i)| entries[i as usize]).collect();
        let by_id: rustc_hash::FxHashMap<&'a LayerId, usize> =
            ordered.iter().enumerate().map(|(i, (id, _))| (*id, i)).collect();

        let count = ordered.len();
        scratch.parents.clear();
        scratch.parents.resize(count, u32::MAX);
        for (i, (_, node)) in ordered.iter().enumerate() {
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
        for (i, (_, node)) in ordered.iter().enumerate() {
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
        for (i, (_, node)) in ordered.iter().enumerate() {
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
        let mut stack: Vec<(usize, bool)> = (0..root_count)
            .rev()
            .map(|k| (scratch.pool[(root_start + k) as usize], false))
            .collect();
        while let Some((i, expanded)) = stack.pop() {
            if expanded {
                if ordered[i].1.layer.is_group() {
                    scratch.postorder.push(i);
                }
                continue;
            }
            if ordered[i].1.layer.is_group() {
                stack.push((i, true));
            }
            let (start, len) = scratch.spans[i];
            for k in (0..len).rev() {
                stack.push((scratch.pool[(start + k) as usize], false));
            }
        }

        let FrameTreeScratch {
            spans, pool, postorder, ..
        } = scratch;
        let keys: Vec<&'a LayerId> = ordered.iter().map(|(id, _)| *id).collect();
        let entries: Vec<&'a Node> = ordered.into_iter().map(|(_, n)| n).collect();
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
        if layer.visible && emitted.get(i).copied().unwrap_or(false) {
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
                Frame::Emit(idx) => {
                    let id = self.keys[idx];
                    let layer = &self.entries[idx].layer;
                    let has_surface = !matches!(layer.texture, crate::layer::TextureRef::None) || produced.contains(id);
                    if layer.visible && has_surface && layer.alpha > 0 {
                        out.push(self.state.op_for_layer(layer, cache));
                    }
                }
            }
        }
    }
}
