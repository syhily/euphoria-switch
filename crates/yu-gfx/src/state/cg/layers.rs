use std::collections::BTreeMap;
use std::sync::Arc;

use yu_model::event::ArgValue;
use yu_model::value::Value;

use crate::error;
use crate::layer::BlendMode;
use crate::layer::CopyId;
use crate::layer::Layer;
use crate::layer::LayerId;
use crate::layer::LayerKind;
use crate::layer::LayerStatus;
use crate::layer::SizeU32;
use crate::layer::TextureRef;
use crate::path;
use crate::state::FrozenVersion;
use crate::state::GfxState;
use crate::state::query::int_arg;
use crate::state::text::TextSurface;
impl GfxState {
    pub(crate) fn publish_empty_file_canvas(&mut self, path: &LayerId) {
        let Some(size) = self.nodes.get(path).and_then(|node| node.layer.image_size()) else {
            return;
        };
        let Some(fill) = crate::FrozenFill::empty_file_canvas(size) else {
            return;
        };
        let id = CopyId(self.next_copy());
        self.frozen_pixels.insert(
            id,
            FrozenVersion {
                owner: path.clone(),
                surface: crate::FrozenSurface::Fill(fill),
                tinted_glyph: false,
            },
        );
        let layer = Arc::make_mut(&mut self.nodes.get_mut(path).expect("empty file layer exists").layer);
        layer.texture = TextureRef::Snapshot(id);
        layer.fill = None;

        layer.alpha_aware = false;
    }

    pub fn apply_cgend(&mut self, args: &[ArgValue]) {
        let mut id: Option<&[u8]> = None;
        let mut idno: Option<i64> = None;
        for a in args {
            let Some(name) = self.cgend_names.get(usize::from(a.slot)).cloned().flatten() else {
                self.arg_slot_missing("CGEND", a.slot);
                continue;
            };
            match &*name {
                "ID" => match &a.value {
                    Value::Str(b) => id = Some(b.as_slice()),
                    _ => self.arg_type("CGEND", "ID", "string", &a.value),
                },
                "IDNO" => match int_arg(&a.value) {
                    Some(n) => idno = Some(n),
                    None => self.arg_type("CGEND", "IDNO", "integer", &a.value),
                },
                _ => {}
            }
        }
        let Some(id) = id else {
            self.push_diag(
                "CGEND",
                error::recoverable(error::code::ARG_MISSING, "CGEND missing ID"),
            );
            return;
        };
        let mut path_buf = smallvec::SmallVec::<[u8; 64]>::new();
        path::normalize_into(id, idno, id.ends_with(b"/"), &mut path_buf);
        if path::space_error(id) {
            self.push_diag(
                "CGEND",
                error::recoverable(
                    error::code::LAYER_INVALID_ID,
                    format!(
                        "ID `{}` holds a space (classifier error 100242): command skipped",
                        String::from_utf8_lossy(id)
                    ),
                ),
            );
            return;
        }
        if path_buf.as_slice() == b":/" {
            self.push_diag(
                "CGEND",
                error::recoverable(error::code::LAYER_INVALID_ID, "cannot delete the root `:/`"),
            );
            return;
        }
        let Some(existing_id) = self.nodes.get(path_buf.as_slice()).map(|n| n.layer.id.clone()) else {
            self.push_diag(
                "CGEND",
                error::verbose(
                    error::code::LAYER_ALREADY_ABSENT,
                    "deleting layer that never existed (idempotent no-op)",
                ),
            );
            return;
        };
        let removed = self.remove_subtree(&existing_id);

        self.pending_removed.extend(removed.iter().cloned());

        if self.text_draws.keys().any(|id| removed.contains(id)) {
            self.text_draws.retain(|id, _| !removed.contains(id));
            self.bump_text_draws();
        }
        if self
            .text_surface
            .layer
            .as_ref()
            .is_some_and(|layer| removed.contains(layer))
        {
            let rev = self.text_surface.rev.wrapping_add(1);
            self.text_surface = TextSurface {
                rev,
                ..TextSurface::default()
            };
            self.text_pending = None;
        }
        if existing_id.as_bytes() == b":/W0" && !self.nodes.contains_key(b":/W0".as_slice()) {
            self.ensure_w0();
        }
    }

    pub(crate) fn create_cgact_target(&mut self, path: &LayerId, texture: TextureRef, size: Option<SizeU32>) -> bool {
        if !self.parent_group_exists(path) {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::LAYER_MISSING,
                    format!(
                        "CGACT target `{}`'s parent set does not exist or is not a layer group (engine error 0x18786): target not created",
                        path.display()
                    ),
                ),
            );
            return false;
        }
        self.create_image(path, texture, size);
        if let Some(node) = self.nodes.get_mut(path) {
            std::sync::Arc::make_mut(&mut node.layer).z = 1;
        }
        true
    }

    pub fn create_image(&mut self, path: &LayerId, texture: TextureRef, size: Option<SizeU32>) {
        if self.nodes.contains_key(path) {
            return;
        }

        self.glyph_chains.remove(path);
        self.layer_tail.remove(path);

        self.baked_images.borrow_mut().remove(path);

        let frame_start = self.frame_start_seq;
        if self.image_target_counts.contains_key(path) || self.image_source_counts.contains_key(path) {
            let previous_len = self.image_log.len();
            self.image_log.retain(|i| {
                let target = i.target.as_ref().unwrap_or(&i.source);
                if target == path {
                    return i.seq >= frame_start;
                }
                if i.source == *path {
                    let immutable_source = matches!(
                        i.source_texture,
                        Some(TextureRef::Snapshot(_) | TextureRef::Asset(_) | TextureRef::Movie { .. })
                    );
                    return i.seq >= frame_start || immutable_source;
                }
                true
            });
            if self.image_log.len() != previous_len {
                self.rebuild_log_indices();
            }
        }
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
            kind: LayerKind::Image { size },
            texture,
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
}
