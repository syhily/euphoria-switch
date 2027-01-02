use std::collections::BTreeSet;
use std::rc::Rc;

use rustc_hash::FxHashMap;

use crate::LayerId;
use crate::SizeU32;
use crate::layer::Layer;
use crate::layer::LayerKind;
use crate::path;
use crate::state::node::Node;

pub struct LayerTree {
    pub nodes: FxHashMap<LayerId, Node>,

    pub(super) roots: rustc_hash::FxHashSet<LayerId>,

    pub(super) frame_order: std::cell::RefCell<Option<Vec<LayerId>>>,

    pub(super) tree_scratch: std::cell::RefCell<crate::state::frame::tree::FrameTreeScratch>,

    pub(super) seq: u64,

    pub(super) texture_seq: u64,

    pub frame_start_seq: u64,

    pub(super) path_interner: crate::path::PathInterner,

    pub(super) recently_removed: rustc_hash::FxHashSet<LayerId>,
}

impl LayerTree {
    pub fn layer(&self, id: &LayerId) -> Option<&Layer> {
        self.nodes.get(id).map(|n| n.layer.as_ref())
    }
    pub(crate) fn set_scaled_size(&mut self, id: &LayerId, size: SizeU32) {
        if let Some(node) = self.nodes.get_mut(id) {
            let layer = Rc::make_mut(&mut node.layer);
            layer.kind = LayerKind::Image { size: Some(size) };
            layer.display_rect = None;
            self.invalidate_order(id);
        }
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
            Rc::make_mut(&mut node.layer).seq = seq;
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
    pub(crate) fn next_seq(&mut self) -> u64 {
        let s = self.seq;
        self.seq += 1;
        s
    }
    pub(crate) fn next_texture_seq(&mut self) -> u64 {
        let s = self.texture_seq;
        self.texture_seq += 1;
        s
    }
    pub(crate) fn parent_group_exists(&self, path: &LayerId) -> bool {
        let Some(parent) = path::parent(path) else {
            return true;
        };
        if path::is_root(&parent) {
            return true;
        }
        self.nodes.get(&parent).is_some_and(|node| node.layer.is_group())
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
}
