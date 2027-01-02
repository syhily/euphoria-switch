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

    pub(crate) fn ensure_w0(&mut self) {
        let w0 = Self::w0();
        if self.tree.nodes.contains_key(&w0) {
            return;
        }
        let layer = Layer {
            id: w0.clone(),
            seq: self.tree.next_seq(),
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

    pub fn create_group(&mut self, path: &LayerId) {
        if self.tree.nodes.contains_key(path) {
            return;
        }
        let layer = Layer {
            id: path.clone(),
            seq: self.tree.next_seq(),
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

            self.tree.invalidate_order(&parent);
        } else {
            self.tree.roots.insert(path.clone());
        }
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
