use std::rc::Rc;

use crate::error;
use crate::layer::EngineValue;
use crate::layer::LayerId;
use crate::layer::LayerKind;
use crate::layer::SizeU32;
use crate::layer::TextureRef;
use crate::state::GfxState;
use crate::state::params::apply_layer_params;

pub(super) struct CgImageRequest<'a> {
    pub path: &'a LayerId,
    pub existing: Option<bool>,
    pub file: Option<TextureRef>,
    pub empty_file: bool,
    pub dir_shaped_file: bool,
    pub params: &'a [(std::rc::Rc<str>, EngineValue, bool)],
    pub compound: &'a [(std::rc::Rc<str>, u8)],
}

impl GfxState {
    pub(super) fn apply_cg_image(&mut self, input: CgImageRequest<'_>) {
        let CgImageRequest {
            path,
            existing,
            file,
            empty_file,
            dir_shaped_file,
            params,
            compound,
        } = input;
        let (empty_file, dir_shaped_file) = (empty_file, dir_shaped_file);
        if let Some(TextureRef::Asset(key)) = &file
            && !key.is_empty()
            && !self.preloaded.contains(key.as_ref())
        {
            self.preloaded.insert(key.to_vec());
            self.preload_pending.insert(key.to_vec());
        }

        if existing.is_none() {
            let has_rid = params.iter().any(|(name, _, _)| &**name == "RID");
            if file.is_none() {
                if has_rid {
                    self.push_diag(
                    "CG",
                    error::unimplemented(
                        error::code::IMAGE_RID_UNSUPPORTED,
                        "CG has only RID and the layer does not exist: the resource-map image provider is not implemented,\
                         official builds the layer via the resource tree; this kernel creates no ghost layers",
                    ),
                );
                    return;
                }

                return;
            } else {
                if !params.iter().any(|(name, _, _)| &**name == "Z") {
                    self.push_diag(
                        "CG",
                        error::recoverable(
                            error::code::IMAGE_Z_MISSING,
                            "CG creates a layer only with FILE or RID and Z: Z is missing (engine error 0x18790)",
                        ),
                    );
                    return;
                }
                let texture = file.clone().expect("file checked above");
                self.create_image(path, texture, None);
                if empty_file {
                    let layer = Rc::make_mut(
                        &mut self
                            .nodes
                            .get_mut(path)
                            .expect("empty file just created the layer")
                            .layer,
                    );
                    layer.kind = LayerKind::Image {
                        size: Some(SizeU32 { width: 1, height: 1 }),
                    };
                    layer.fill = Some([128, 128, 128, 0]);
                    layer.alpha_aware = false;
                }
            }
        } else if let Some(texture) = file {
            let replacement_size = match &texture {
                _ if empty_file => Some(SizeU32 { width: 1, height: 1 }),
                TextureRef::Asset(key) => self.asset_sizes.get(key.as_ref()).copied(),
                _ => None,
            };
            let resets_size = empty_file || matches!(&texture, TextureRef::Asset(_));
            if self.nodes.contains_key(path) {
                self.forget_pixels(path);
            }
            if let Some(node) = self.nodes.get_mut(path) {
                let layer = Rc::make_mut(&mut node.layer);
                layer.texture = texture;

                layer.display_rect = None;
                if resets_size {
                    layer.kind = LayerKind::Image { size: replacement_size };
                }

                layer.alpha_aware = false;
                layer.fill = if empty_file {
                    Some([128, 128, 128, 0])
                } else {
                    dir_shaped_file.then_some([0, 0, 0, 0])
                };

                layer.reset_status();
            }
            let released = self.prune_rebound_image_ops(path, true);
            self.prune_copy_log(|c| c.dest == *path || released.contains(&c.id));
            self.baked_images.borrow_mut().remove(path);

            self.glyph_chains.remove(path);

            self.layer_tail.remove(path);

            self.clear_layer_texts(path);
        }

        let copy_rect = if params.iter().any(|(name, _, _)| &**name == "SX" || &**name == "SY") {
            self.nodes
                .get(path)
                .and_then(|n| n.layer.display_rect.map(|id| self.snapshot_display_size(id)))
        } else {
            None
        };
        let has_z = existing.is_some() && params.iter().any(|(name, _, _)| &**name == "Z");
        let (diags, prev_z, new_z, alpha_changed) = {
            let node = self.nodes.get_mut(path).expect("layer just ensured");
            let prev = (node.layer.alpha > 0, node.layer.z);
            let diags = apply_layer_params(Rc::make_mut(&mut node.layer), params, compound, false, copy_rect);
            (diags, prev.1, node.layer.z, (node.layer.alpha > 0) != prev.0)
        };
        let z_reordered = has_z && self.reinsert_z_tail(path, prev_z, new_z);
        if alpha_changed || z_reordered || new_z != prev_z {
            self.invalidate_order(path);
        }
        for d in diags {
            self.push_diag("CG", d);
        }

        if dir_shaped_file && let Some(node) = self.nodes.get_mut(path) {
            let layer = Rc::make_mut(&mut node.layer);
            if layer.fill.is_none() {
                layer.fill = Some([0, 0, 0, 0]);
            }
        }
        if empty_file {
            self.publish_empty_file_canvas(path);
        }
        self.record_mask_op(path, params);
    }
}
