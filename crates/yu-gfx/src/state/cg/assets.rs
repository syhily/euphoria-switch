use std::rc::Rc;

use crate::HoldKind;
use crate::error;
use crate::layer::CopyId;
use crate::layer::LayerId;
use crate::layer::LayerKind;
use crate::layer::SizeU32;
use crate::layer::TextureRef;
use crate::state::FrozenVersion;
use crate::state::GfxState;
use crate::surface::Pixels;

impl GfxState {
    pub fn set_asset_size(&mut self, key: &[u8], size: SizeU32) {
        self.windows_state.invalidate_frame();
        self.assets.asset_sizes.insert(key.to_vec(), size);
    }

    pub fn set_layer_asset(&mut self, id: &LayerId, key: Vec<u8>, size: SizeU32) -> bool {
        self.windows_state.invalidate_frame();
        self.assets.asset_sizes.insert(key.clone(), size);

        let mut created = false;
        if !self.tree.nodes.contains_key(id) {
            if !self.tree.parent_group_exists(id) {
                self.push_diag(
                    "LOAD",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!(
                            "LOAD layer `{}`'s parent set does not exist or is not a layer group (engine error 0x18786): layer not created",
                            id.display()
                        ),
                    ),
                );
                return false;
            }
            self.create_image(id, TextureRef::Asset(std::sync::Arc::from(key.as_slice())), Some(size));
            created = true;
        }
        self.push_diag(
            "LOAD",
            error::verbose(
                error::code::TEXTURE_MISSING,
                format!(
                    "LOAD[ID] layer `{}` image {}x{} (created={created})",
                    id.display(),
                    size.width,
                    size.height
                ),
            ),
        );
        self.forget_pixels(id);
        let Some(node) = self.tree.nodes.get_mut(id) else {
            return false;
        };
        let layer = Rc::make_mut(&mut node.layer);
        layer.texture = TextureRef::Asset(std::sync::Arc::from(key));

        layer.display_rect = None;
        layer.kind = LayerKind::Image { size: Some(size) };
        layer.fill = None;

        layer.alpha = 256;
        layer.pending_alpha = 0;
        layer.pending_alpha_dirty = false;
        layer.visible = true;
        layer.pending_visible = false;
        layer.pending_visible_dirty = false;
        layer.reset_status();
        self.tree.invalidate_order(id);
        self.retire_surface_versions();
        true
    }

    pub fn install_captured(&mut self, id: &LayerId, size: SizeU32, rgba: Vec<u8>) -> bool {
        if u64::from(size.width) * u64::from(size.height) * 4 != rgba.len() as u64
            || size.width == 0
            || size.height == 0
        {
            self.push_diag(
                "LOAD",
                error::recoverable(
                    error::code::ARG_TYPE,
                    "LOAD[ID] image dimensions do not match its pixels",
                ),
            );
            return false;
        }
        self.windows_state.invalidate_frame();
        if !self.tree.nodes.contains_key(id) {
            if !self.tree.parent_group_exists(id) {
                self.push_diag(
                    "LOAD",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!(
                            "LOAD layer `{}`'s parent set does not exist or is not a layer group (engine error 0x18786): layer not created",
                            id.display()
                        ),
                    ),
                );
                return false;
            }
            self.create_image(id, TextureRef::None, Some(size));
        }
        self.forget_pixels(id);
        let surface = crate::FrozenSurface::Asset(crate::surface::FrozenAsset::from_full_pixels(
            Rc::default(),
            None,
            Pixels::new_as(
                crate::surface::Texture {
                    width: size.width,
                    height: size.height,
                    rgba,
                },
                HoldKind::LiveSurface,
            ),
        ));
        let copy_id = crate::layer::CopyId(self.surfaces.next_copy());
        let command = self.surface_command(id, crate::surface::command::SurfaceOp::Load, None);
        self.publish_surface(command, copy_id, Rc::new(surface.clone()));
        self.surfaces.frozen_pixels.insert(
            copy_id,
            FrozenVersion {
                owner: id.clone(),
                surface,
                tinted_glyph: false,
            },
        );
        self.text.glyph_chains.remove(id);
        self.clear_layer_texts(id);
        let Some(node) = self.tree.nodes.get_mut(id) else {
            return false;
        };
        let layer = Rc::make_mut(&mut node.layer);
        layer.texture = TextureRef::Snapshot(copy_id);
        layer.display_rect = Some(copy_id);
        layer.kind = LayerKind::Image { size: None };
        layer.fill = None;
        layer.alpha_aware = true;
        layer.alpha = 256;
        layer.pending_alpha = 0;
        layer.pending_alpha_dirty = false;
        layer.visible = true;
        layer.pending_visible = false;
        layer.pending_visible_dirty = false;
        layer.reset_status();
        self.tree.invalidate_order(id);
        self.push_diag(
            "LOAD",
            error::verbose(
                error::code::TEXTURE_MISSING,
                format!(
                    "LOAD[ID] layer `{}` image {}x{} installed as a surface version",
                    id.display(),
                    size.width,
                    size.height
                ),
            ),
        );
        true
    }

    pub(crate) fn resident_asset(&self, key: &[u8], kind: HoldKind) -> Option<crate::FrozenAsset> {
        if let Some(asset) = self.assets.resident_assets.freeze(key, kind) {
            return Some(asset);
        }
        if self.assets.resident_assets.is_missing(key) {
            return None;
        }
        let loader = self.assets.asset_loader.as_ref()?;
        let pixels = match loader(key, kind) {
            Some(pixels) => pixels,
            None => {
                self.assets.resident_assets.mark_missing(key);
                return None;
            }
        };
        self.assets.resident_assets.publish(std::rc::Rc::from(key), &pixels);
        self.assets.resident_assets.freeze(key, kind)
    }
}

impl GfxState {
    pub(crate) fn snapshot_display_size(&self, id: CopyId) -> Option<crate::SizeU32> {
        self.surfaces.frozen_surface(id).map(crate::FrozenSurface::size)
    }

    pub(crate) fn retire_frozen_pixels(&mut self) {
        self.surfaces.frozen_pixels.retain(|id, version| {
            self.tree.nodes.get(&version.owner).is_some_and(|node| {
                node.layer.texture == crate::TextureRef::Snapshot(*id) || node.layer.display_rect == Some(*id)
            })
        });
    }
}
