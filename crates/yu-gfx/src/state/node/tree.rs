use std::collections::BTreeSet;
use std::rc::Rc;

use yu_model::event::ArgValue;

use crate::layer::Layer;
use crate::layer::LayerId;
use crate::layer::LayerKind;
use crate::layer::SizeU32;
use crate::path;
use crate::state::GfxState;
use crate::state::node::Node;
use crate::state::node::OwnedArg;
use crate::state::query::viewport_to_size;

impl GfxState {
    pub(crate) fn w0() -> LayerId {
        LayerId::new(b":/W0")
    }

    pub(crate) fn is_main_group(&self, id: &LayerId) -> bool {
        let main = self
            .windows_state
            .windows
            .get(&0)
            .and_then(|w| w.layer_set.as_ref())
            .unwrap_or(&self.config.main_layer_set);
        main == id || main.as_bytes().iter().eq(id.as_bytes().iter().filter(|b| **b != b'/'))
    }

    pub(crate) fn is_window_root(&self, id: &LayerId) -> bool {
        self.is_main_group(id)
            || self
                .windows_state
                .windows
                .values()
                .any(|w| w.layer_set.as_ref() == Some(id))
    }

    pub(crate) fn set_canvas_size(&self, id: &LayerId, layer: &Layer) -> SizeU32 {
        layer.group_size().unwrap_or_else(|| {
            if self.is_window_root(id) {
                viewport_to_size(self.config.viewport)
            } else {
                SizeU32 { width: 0, height: 0 }
            }
        })
    }

    pub(crate) fn resolved_owned(&self, command: &str, args: &[ArgValue]) -> Vec<OwnedArg> {
        let names = self.script.params.names_for(command).unwrap_or(&[]);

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
        std::mem::take(&mut self.assets.preload_pending).into_iter().collect()
    }

    pub(crate) fn next_seq(&mut self) -> u64 {
        let s = self.tree.seq;
        self.tree.seq += 1;
        s
    }

    pub fn next_copy(&mut self) -> u64 {
        let c = self.surfaces.copy_seq;
        self.surfaces.copy_seq += 1;
        c
    }

    pub(crate) fn next_texture_seq(&mut self) -> u64 {
        let s = self.tree.texture_seq;
        self.tree.texture_seq += 1;
        s
    }

    pub(crate) fn ensure_w0(&mut self) {
        let w0 = Self::w0();
        if self.tree.nodes.contains_key(&w0) {
            return;
        }
        let layer = Layer {
            id: w0.clone(),
            seq: self.next_seq(),
            kind: LayerKind::Group {
                size: Some(viewport_to_size(self.config.viewport)),
            },
            ..Default::default()
        };
        *self.tree.frame_order.get_mut() = None;
        self.tree.roots.insert(w0.clone());
        self.tree.nodes.insert(
            w0,
            Node {
                layer: Rc::new(layer),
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
        self.tree.nodes.get(&parent).is_some_and(|node| node.layer.is_group())
    }

    pub fn create_group(&mut self, path: &LayerId) {
        if self.tree.nodes.contains_key(path) {
            return;
        }
        let layer = Layer {
            id: path.clone(),
            seq: self.next_seq(),
            kind: LayerKind::Group { size: None },
            ..Default::default()
        };
        self.insert_node(path, layer);
    }

    pub(crate) fn insert_node(&mut self, path: &LayerId, layer: Layer) {
        let parent = path::parent(path).filter(|p| !path::is_root(p));
        *self.tree.frame_order.get_mut() = None;
        self.surfaces.surfaces.borrow_mut().drop_slot(path);
        self.tree.nodes.insert(
            path.clone(),
            Node {
                layer: Rc::new(layer),
                parent: parent.clone(),
                children: rustc_hash::FxHashSet::default(),
                order: std::cell::RefCell::new(None),
                composite: Default::default(),
            },
        );
        if let Some(parent) = parent {
            if let Some(p) = self.tree.nodes.get_mut(&parent) {
                p.children.insert(path.clone());

                *p.order.borrow_mut() = None;
            }

            self.invalidate_order(&parent);
        } else {
            self.tree.roots.insert(path.clone());
        }
    }

    pub fn remove_subtree(&mut self, path: &LayerId) -> BTreeSet<LayerId> {
        *self.tree.frame_order.get_mut() = None;
        let mut removed = BTreeSet::new();
        let mut stack = vec![path.clone()];
        while let Some(p) = stack.pop() {
            if let Some(node) = self.tree.nodes.remove(&p) {
                if node.parent.is_none() {
                    self.tree.roots.remove(&p);
                }
                removed.insert(p.clone());

                stack.extend(node.children);
            }
        }
        if let Some(parent) = path::parent(path).filter(|p| !path::is_root(p)) {
            if let Some(p) = self.tree.nodes.get_mut(&parent) {
                p.children.remove(path);
                *p.order.borrow_mut() = None;
            }

            self.invalidate_order(&parent);
        }

        removed
    }

    pub(crate) fn flush_pending_removals(&mut self) {
        if self.tree.recently_removed.is_empty() {
            return;
        }
        let removed = std::mem::take(&mut self.tree.recently_removed);
        self.text.glyph_chains.retain(|id, _| !removed.contains(id));
        for id in &removed {
            self.forget_pixels(id);
        }
    }
}
