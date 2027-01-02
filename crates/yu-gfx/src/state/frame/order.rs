use std::rc::Rc;

use crate::layer::LayerId;
use crate::state::GfxState;
use crate::state::Node;

impl GfxState {
    pub fn child_order(&self, node: &Node) -> std::rc::Rc<[LayerId]> {
        if let Some(hit) = node.order.borrow().as_ref() {
            return std::rc::Rc::clone(hit);
        }
        let sorted = self.build_order(&node.children);
        *node.order.borrow_mut() = Some(std::rc::Rc::clone(&sorted));
        sorted
    }

    pub(crate) fn build_order(&self, children: &rustc_hash::FxHashSet<LayerId>) -> std::rc::Rc<[LayerId]> {
        let mut keyed: Vec<(i64, u64, LayerId)> = children
            .iter()
            .filter_map(|id| {
                let node = self.tree.nodes.get(id)?;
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
        let Some(node) = self.tree.nodes.get(id) else {
            return false;
        };
        let seq = node.layer.seq;
        let siblings = match node.parent.as_ref().and_then(|p| self.tree.nodes.get(p)) {
            Some(parent) => &parent.children,
            None => &self.tree.roots,
        };
        siblings.iter().any(|sib_id| {
            sib_id != id
                && self
                    .tree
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
        if let Some(node) = self.tree.nodes.get_mut(id) {
            Rc::make_mut(&mut node.layer).seq = seq;
            return true;
        }
        false
    }

    pub fn invalidate_order(&self, id: &LayerId) {
        self.tree.frame_order.borrow_mut().take();
        let Some(parent) = self.tree.nodes.get(id).and_then(|n| n.parent.as_ref()) else {
            return;
        };
        if let Some(p) = self.tree.nodes.get(parent) {
            *p.order.borrow_mut() = None;
        }
    }
}
