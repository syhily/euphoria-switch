use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::sync::Arc;

use yu_model::event::ArgValue;

use crate::layer::BlendMode;
use crate::layer::Layer;
use crate::layer::LayerId;
use crate::layer::LayerKind;
use crate::layer::LayerStatus;
use crate::layer::SizeU32;
use crate::layer::TextureRef;
use crate::path;
use crate::state::GfxState;
use crate::state::node::Node;
use crate::state::node::OwnedArg;
use crate::state::query::viewport_to_size;
impl GfxState {
    pub(crate) fn w0() -> LayerId {
        LayerId::new(b":/W0".to_vec())
    }

    pub(crate) fn is_main_group(&self, id: &LayerId) -> bool {
        self.windows
            .get(&0)
            .and_then(|w| w.layer_set.as_ref())
            .unwrap_or(&self.config.main_layer_set)
            == id
    }

    pub(crate) fn is_window_root(&self, id: &LayerId) -> bool {
        self.is_main_group(id) || self.windows.values().any(|w| w.layer_set.as_ref() == Some(id))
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
        let names = self.params.names_for(command).unwrap_or(&[]);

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
        std::mem::take(&mut self.preload_pending).into_iter().collect()
    }

    pub(crate) fn next_seq(&mut self) -> u64 {
        let s = self.seq;
        self.seq += 1;
        s
    }

    pub fn next_copy(&mut self) -> u64 {
        let c = self.copy_seq;
        self.copy_seq += 1;
        c
    }

    pub(crate) fn next_texture_seq(&mut self) -> u64 {
        let s = self.texture_seq;
        self.texture_seq += 1;
        s
    }

    pub(crate) fn ensure_w0(&mut self) {
        let w0 = Self::w0();
        if self.nodes.contains_key(&w0) {
            return;
        }
        let layer = Layer {
            id: w0.clone(),
            seq: self.next_seq(),
            z: 0,
            alpha: 256,
            pending_alpha: 0,
            pending_alpha_dirty: false,
            blend: BlendMode::Normal,
            visible: true,
            pending_visible: false,
            pending_visible_dirty: false,
            kind: LayerKind::Group {
                size: Some(viewport_to_size(self.config.viewport)),
            },
            texture: TextureRef::None,
            display_rect: None,
            fill: None,
            parts: Vec::new(),
            transform: Default::default(),
            mask: None,
            transition: None,
            clip: None,
            tex: 0,
            alpha_aware: false,
            movie: None,
            status: LayerStatus::Executable,
            texture_status: LayerStatus::Executable,
            param_status: LayerStatus::Executable,
            extra: BTreeMap::new(),
        };
        *self.frame_order.get_mut() = None;
        self.roots.insert(w0.clone());
        self.nodes.insert(
            w0,
            Node {
                layer: Arc::new(layer),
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
        self.nodes.get(&parent).is_some_and(|node| node.layer.is_group())
    }

    pub fn create_group(&mut self, path: &LayerId) {
        if self.nodes.contains_key(path) {
            return;
        }
        self.baked_images.borrow_mut().remove(path);
        let layer = Layer {
            id: path.clone(),
            seq: self.next_seq(),
            z: 0,
            alpha: 256,
            pending_alpha: 0,
            pending_alpha_dirty: false,
            blend: BlendMode::Normal,
            visible: true,
            pending_visible: false,
            pending_visible_dirty: false,
            kind: LayerKind::Group { size: None },
            texture: TextureRef::None,
            display_rect: None,
            fill: None,
            parts: Vec::new(),
            transform: Default::default(),
            mask: None,
            transition: None,
            clip: None,
            tex: 0,
            alpha_aware: false,
            movie: None,
            status: LayerStatus::Executable,
            texture_status: LayerStatus::Executable,
            param_status: LayerStatus::Executable,
            extra: BTreeMap::new(),
        };
        self.insert_node(path, layer);
    }

    pub(crate) fn resize_layer_record(&mut self, dest: &LayerId, new_w: i64, new_h: i64) {
        if let Some(node) = self.nodes.get_mut(dest) {
            let layer = Arc::make_mut(&mut node.layer);
            layer.kind = LayerKind::Image {
                size: Some(SizeU32 {
                    width: new_w as u32,
                    height: new_h as u32,
                }),
            };
            layer.display_rect = None;
            self.invalidate_order(dest);
        }
    }

    pub(crate) fn insert_node(&mut self, path: &LayerId, layer: Layer) {
        self.pending_removed.remove(path);
        let parent = path::parent(path).filter(|p| !path::is_root(p));
        *self.frame_order.get_mut() = None;
        self.nodes.insert(
            path.clone(),
            Node {
                layer: Arc::new(layer),
                parent: parent.clone(),
                children: rustc_hash::FxHashSet::default(),
                order: std::cell::RefCell::new(None),
                composite: Default::default(),
            },
        );
        if let Some(parent) = parent {
            if let Some(p) = self.nodes.get_mut(&parent) {
                p.children.insert(path.clone());

                *p.order.borrow_mut() = None;
            }

            self.invalidate_order(&parent);
        } else {
            self.roots.insert(path.clone());
        }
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

    pub(crate) fn flush_pending_removals(&mut self) {
        if self.pending_removed.is_empty() {
            return;
        }
        let removed = std::mem::take(&mut self.pending_removed);
        self.drop_ops_for(&removed);
        self.glyph_chains.retain(|id, _| !removed.contains(id));

        self.layer_tail.retain(|id, _| !removed.contains(id));
    }
}
