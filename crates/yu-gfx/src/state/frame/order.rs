use std::sync::Arc;

use crate::layer::LayerId;
use crate::state::GfxState;
use crate::state::Node;
use crate::state::frame::ProbeCache;
impl GfxState {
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

    pub(crate) fn build_order(&self, children: &rustc_hash::FxHashSet<LayerId>) -> std::rc::Rc<[LayerId]> {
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
        keyed.into_iter().map(|(_, _, id)| id).collect::<Vec<_>>().into()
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
}
