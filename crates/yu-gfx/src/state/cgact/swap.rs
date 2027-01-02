use std::rc::Rc;

use crate::error;
use crate::layer::Layer;
use crate::layer::LayerId;
use crate::layer::TextureRef;
use crate::state::GfxState;

impl GfxState {
    pub(crate) fn cgact_swap(&mut self, source: &LayerId, dest: &LayerId, image_only: bool) {
        if self.tree.nodes.contains_key(source)
            && !self.tree.nodes.contains_key(dest)
            && !self.create_cgact_target(dest, TextureRef::None, None)
        {
            return;
        }
        if !self.tree.nodes.contains_key(source) || !self.tree.nodes.contains_key(dest) {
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
        if self.tree.nodes[source].layer.is_group() || self.tree.nodes[dest].layer.is_group() {
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::COPY_UNSUPPORTED,
                    "layer-group SWAP is not evidenced (image layers only)",
                ),
            );
            return;
        }

        let src = Rc::clone(&self.tree.nodes[source].layer);
        let dst = Rc::clone(&self.tree.nodes[dest].layer);
        let src_alpha_aware = self.layer_pixel_alpha(&src);
        let dst_alpha_aware = self.layer_pixel_alpha(&dst);
        {
            let Some(s) = self.tree.nodes.get_mut(source) else {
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
            let Some(d) = self.tree.nodes.get_mut(dest) else {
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
            let Some(s) = self.tree.nodes.get_mut(source) else {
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
            let Some(d) = self.tree.nodes.get_mut(dest) else {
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

            self.tree.invalidate_order(source);
            self.tree.invalidate_order(dest);
        }

        for (texture, owner) in [(&src.texture, dest), (&dst.texture, source)] {
            if let TextureRef::Snapshot(id) = texture
                && let Some(version) = self.surfaces.frozen_pixels.get_mut(id)
            {
                version.owner = owner.clone();
            }
        }
        let src_texts = self.text.text_draws.remove(source);
        let dst_texts = self.text.text_draws.remove(dest);
        let texts_changed = src_texts.is_some() || dst_texts.is_some();
        if let Some(mut t) = src_texts {
            for d in &mut t.draws {
                d.target = dest.clone();
            }
            self.text.text_revision_seq = self.text.text_revision_seq.wrapping_add(1);
            t.revision = self.text.text_revision_seq;
            self.text.text_draws.insert(dest.clone(), t);
        }
        if let Some(mut t) = dst_texts {
            for d in &mut t.draws {
                d.target = source.clone();
            }
            self.text.text_revision_seq = self.text.text_revision_seq.wrapping_add(1);
            t.revision = self.text.text_revision_seq;
            self.text.text_draws.insert(source.clone(), t);
        }
        if texts_changed {
            self.text.bump_text_draws();
        }
        self.swap_layer_bindings(source, dest);
    }
}

trait NameEntries<V> {
    fn take_entry(&mut self, key: &LayerId) -> Option<V>;

    fn put_entry(&mut self, key: LayerId, value: V);
}

impl<V> NameEntries<V> for std::collections::BTreeMap<LayerId, V> {
    fn take_entry(&mut self, key: &LayerId) -> Option<V> {
        self.remove(key)
    }

    fn put_entry(&mut self, key: LayerId, value: V) {
        self.insert(key, value);
    }
}

impl<V> NameEntries<V> for rustc_hash::FxHashMap<LayerId, V> {
    fn take_entry(&mut self, key: &LayerId) -> Option<V> {
        self.remove(key)
    }

    fn put_entry(&mut self, key: LayerId, value: V) {
        self.insert(key, value);
    }
}

fn swap_entries<V>(map: &mut impl NameEntries<V>, a: &LayerId, b: &LayerId) {
    let a_value = map.take_entry(a);
    let b_value = map.take_entry(b);
    if let Some(value) = a_value {
        map.put_entry(b.clone(), value);
    }
    if let Some(value) = b_value {
        map.put_entry(a.clone(), value);
    }
}

impl GfxState {
    // The engine swaps layer identities: pixels and their processing history stay with
    // the layer object, so every name-keyed record of that history moves with the name.
    fn swap_layer_bindings(&mut self, a: &LayerId, b: &LayerId) {
        swap_entries(&mut self.text.glyph_chains, a, b);
        swap_entries(&mut self.catch_up.image_results, a, b);
        self.surfaces.surfaces.borrow_mut().swap(a, b);
        for op in &mut self.surfaces.deferred_ops {
            match op {
                crate::state::deferred::DeferredOp::Image(image) => {
                    if image.source == *a {
                        image.source = b.clone();
                    } else if image.source == *b {
                        image.source = a.clone();
                    }
                    if let Some(target) = &mut image.target {
                        if *target == *a {
                            *target = b.clone();
                        } else if *target == *b {
                            *target = a.clone();
                        }
                    }
                }
                crate::state::deferred::DeferredOp::Copy(copy) => {
                    if copy.source == *a {
                        copy.source = b.clone();
                    } else if copy.source == *b {
                        copy.source = a.clone();
                    }
                    if copy.dest == *a {
                        copy.dest = b.clone();
                    } else if copy.dest == *b {
                        copy.dest = a.clone();
                    }
                }
            }
        }
    }
}
