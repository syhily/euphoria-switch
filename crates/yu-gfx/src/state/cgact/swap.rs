use std::rc::Rc;

use crate::error;
use crate::layer::Layer;
use crate::layer::LayerId;
use crate::layer::TextureRef;
use crate::state::GfxState;

impl GfxState {
    pub(crate) fn cgact_swap(&mut self, source: &LayerId, dest: &LayerId, image_only: bool) {
        if self.nodes.contains_key(source)
            && !self.nodes.contains_key(dest)
            && !self.create_cgact_target(dest, TextureRef::None, None)
        {
            return;
        }
        if !self.nodes.contains_key(source) || !self.nodes.contains_key(dest) {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::LAYER_MISSING,
                    format!(
                        "SWAP source/target does not exist: `{}` / `{}`",
                        source.display(),
                        dest.display()
                    ),
                ),
            );
            return;
        }
        if self.nodes[source].layer.is_group() || self.nodes[dest].layer.is_group() {
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::COPY_UNSUPPORTED,
                    "layer-group SWAP is not evidenced (image layers only)",
                ),
            );
            return;
        }

        let src = Rc::clone(&self.nodes[source].layer);
        let dst = Rc::clone(&self.nodes[dest].layer);
        let src_alpha_aware = self.layer_pixel_alpha(&src);
        let dst_alpha_aware = self.layer_pixel_alpha(&dst);
        {
            let Some(s) = self.nodes.get_mut(source) else {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!("the SWAP source vanished during the swap: `{}`", source.display()),
                    ),
                );
                return;
            };
            let layer = Rc::make_mut(&mut s.layer);
            layer.texture = dst.texture.clone();
            layer.fill = dst.fill;
            layer.texture_status = dst.texture_status;
            layer.alpha_aware = dst_alpha_aware;
            layer.kind = dst.kind.clone();
            layer.transform.x = dst.transform.x;
            layer.transform.y = dst.transform.y;
            layer.refresh_status();
        }
        {
            let Some(d) = self.nodes.get_mut(dest) else {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!("the SWAP target vanished during the swap: `{}`", dest.display()),
                    ),
                );
                return;
            };
            let layer = Rc::make_mut(&mut d.layer);
            layer.texture = src.texture.clone();
            layer.fill = src.fill;
            layer.texture_status = src.texture_status;
            layer.alpha_aware = src_alpha_aware;
            layer.kind = src.kind.clone();
            layer.transform.x = src.transform.x;
            layer.transform.y = src.transform.y;
            layer.refresh_status();
        }
        if !image_only {
            let swap_attrs = |a: &mut Layer, b: &Layer| {
                a.display_rect = b.display_rect;
                a.visible = b.visible;
                a.alpha = b.alpha;
                a.blend = b.blend;
                a.transition.clone_from(&b.transition);
            };
            let Some(s) = self.nodes.get_mut(source) else {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!(
                            "the SWAP source vanished during the attribute swap: `{}`",
                            source.display()
                        ),
                    ),
                );
                return;
            };
            swap_attrs(Rc::make_mut(&mut s.layer), &dst);
            let Some(d) = self.nodes.get_mut(dest) else {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!(
                            "the SWAP target vanished during the attribute swap: `{}`",
                            dest.display()
                        ),
                    ),
                );
                return;
            };
            swap_attrs(Rc::make_mut(&mut d.layer), &src);

            self.invalidate_order(source);
            self.invalidate_order(dest);
        }

        for (texture, owner) in [(&src.texture, dest), (&dst.texture, source)] {
            if let TextureRef::Snapshot(id) = texture
                && let Some(version) = self.frozen_pixels.get_mut(id)
            {
                version.owner = owner.clone();
            }
        }
        let src_texts = self.text_draws.remove(source);
        let dst_texts = self.text_draws.remove(dest);
        let texts_changed = src_texts.is_some() || dst_texts.is_some();
        if let Some(mut t) = src_texts {
            for d in &mut t.draws {
                d.target = dest.clone();
            }
            self.text_revision_seq = self.text_revision_seq.wrapping_add(1);
            t.revision = self.text_revision_seq;
            self.text_draws.insert(dest.clone(), t);
        }
        if let Some(mut t) = dst_texts {
            for d in &mut t.draws {
                d.target = source.clone();
            }
            self.text_revision_seq = self.text_revision_seq.wrapping_add(1);
            t.revision = self.text_revision_seq;
            self.text_draws.insert(source.clone(), t);
        }
        if texts_changed {
            self.bump_text_draws();
        }
    }
}
