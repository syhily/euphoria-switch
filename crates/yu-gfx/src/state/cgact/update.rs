use std::rc::Rc;

use crate::error;
use crate::layer::CopyId;
use crate::layer::LayerId;
use crate::layer::LayerStatus;
use crate::layer::SizeU32;
use crate::layer::TextureRef;
use crate::op::CopyRegion;
use crate::state::FrozenVersion;
use crate::state::GfxState;
use crate::state::cg::ImageResult;
use crate::state::cg::SurfaceEdit;

impl GfxState {
    pub(crate) fn update_surface(&mut self, target: &LayerId, flag: Option<bool>, edit: SurfaceEdit<'_>) -> bool {
        let Some(layer) = self.layer(target) else {
            return false;
        };
        if layer.texture_status != LayerStatus::Executable
            || self.image_target_counts.contains_key(target)
            || self.baked_images.borrow().contains_key(target)
        {
            return false;
        }
        let solid = matches!(layer.texture, TextureRef::SolidBlack1x1);
        let previous = match layer.texture {
            TextureRef::Snapshot(id) if self.frozen_surface(id).is_some() => Some(id),
            TextureRef::Snapshot(_) | TextureRef::Movie { .. } | TextureRef::Offscreen(_) => {
                return false;
            }
            _ => None,
        };
        let surface = match (previous, solid, &edit) {
            (_, _, SurfaceEdit::PageClear) => self
                .layer_surface_size(target)
                .and_then(|size| crate::FrozenFill::new(size, [0; 4]))
                .map(crate::FrozenSurface::Fill),
            (
                _,
                _,
                SurfaceEdit::Scale(input, ..)
                | SurfaceEdit::ScaleHundredths(input, ..)
                | SurfaceEdit::Size4(input, ..)
                | SurfaceEdit::Rotation(input, ..)
                | SurfaceEdit::Resize(input, ..)
                | SurfaceEdit::Filter(input, ..),
            ) => self.layer_surface(input),
            (_, _, SurfaceEdit::Meido(_)) => match self.freeze_glyph_input(target, CopyRegion::Full) {
                Ok(surface) => surface,
                Err(()) if self.layer_surface(target).is_some() => {
                    return false;
                }
                Err(()) => {
                    self.push_diag(
                        "CGACT",
                        error::recoverable(
                            error::code::TEXTURE_MISSING,
                            format!("MEIDO could not freeze `{}`", target.display()),
                        ),
                    );
                    return true;
                }
            },
            (_, _, SurfaceEdit::Draw(_) | SurfaceEdit::Merge(..)) => self.layer_surface_with(target, Some(&edit)),
            (_, _, SurfaceEdit::Mask(_)) => self.layer_surface(target),
            (Some(id), _, _) => self.frozen_surface(id).cloned(),
            (_, true, SurfaceEdit::Repaint(_, None)) => crate::FrozenFill::new(
                layer.image_size().unwrap_or(SizeU32 { width: 1, height: 1 }),
                layer.fill.unwrap_or_default(),
            )
            .map(crate::FrozenSurface::Fill),
            _ => self.layer_surface(target),
        };
        let Some(surface) = surface else {
            return false;
        };
        let rotation_source = match &edit {
            SurfaceEdit::Rotation(input, ..) => self.layer_surface(input),
            _ => None,
        };
        let canvas = surface.canvas();
        if matches!(edit, SurfaceEdit::Meido(_)) && !surface.can_tint_glyph() {
            return false;
        }
        if matches!(&edit, SurfaceEdit::Mask(mask) if mask.canvas() != canvas) {
            return false;
        }
        if u64::from(canvas.width) * u64::from(canvas.height) > 128 * 1024 * 1024 / 4
            || self.image_source2_3_counts.contains_key(target)
        {
            return false;
        }
        let cross_file = match edit {
            SurfaceEdit::Scale(input, ..) | SurfaceEdit::ScaleHundredths(input, ..) if input != target => {
                Some(match &layer.texture {
                    TextureRef::Asset(key) => Some(std::rc::Rc::<[u8]>::from(&key[..])),
                    TextureRef::Snapshot(id) => self.frozen_surface(*id).and_then(|s| s.source_file().cloned()),
                    _ => None,
                })
            }
            _ => None,
        };
        let tinted_glyph = match edit {
            SurfaceEdit::Meido(_) => true,
            SurfaceEdit::Scale(input, ..) if input == target => previous
                .and_then(|id| self.frozen_pixels.get(&id))
                .is_some_and(|version| version.tinted_glyph),
            _ => false,
        };

        let identity = Self::scale_identity(&edit)
            .filter(|_| matches!(surface, crate::FrozenSurface::Asset(_)))
            .map(|key| {
                let source = match &edit {
                    SurfaceEdit::Scale(input, ..)
                    | SurfaceEdit::ScaleHundredths(input, ..)
                    | SurfaceEdit::Size4(input, ..) => self.nodes.get(*input).map(|n| n.layer.texture.clone()),
                    _ => None,
                };
                (key, source)
            })
            .and_then(|(key, source)| source.map(|source| (key, source)));
        if let Some((key, ref source)) = identity {
            let current = self.image_results.get(target);
            if current.is_some_and(|last| {
                last.edit == key
                    && last.source == *source
                    && matches!(self.nodes.get(target).map(|n| &n.layer.texture), Some(TextureRef::Snapshot(id)) if *id == last.result)
            }) {
                if let Some(value) = flag
                    && let Some(node) = self.nodes.get_mut(target) {
                        Rc::make_mut(&mut node.layer).alpha_aware = value;
                    }
                return true;
            }
        }
        let shared = identity.as_ref().and_then(|(key, source)| {
            self.image_results
                .values()
                .find(|result| result.edit == *key && result.source == *source)
                .map(|result| result.result)
                .filter(|id| Some(*id) != previous && self.frozen_pixels.contains_key(id))
        });
        if let Some(previous) = previous {
            let pinned = self.snapshot_reads.contains_key(&previous)
                || Self::indirect_readers(&self.screen_snapshots, &self.copy_log, &self.image_log)
                    .any(|id| id == previous);
            if !pinned {
                self.frozen_pixels.remove(&previous);
            }
        }
        let mut filter_new_size = None;
        let mut filter_flag = None;
        let next = match edit {
            SurfaceEdit::PageClear => surface,
            SurfaceEdit::Meido(gain) => surface.tint_glyph(gain),
            SurfaceEdit::Draw(paint) => surface.edit_pixels(|dst| paint(&mut dst.rgba, dst.width, dst.height)),
            SurfaceEdit::Rotation(_, degrees, reuse) => {
                let Some(source) = rotation_source else {
                    return false;
                };
                surface.rotated(&source, degrees, reuse)
            }
            SurfaceEdit::Resize(_, x, y, x2, y2) => match surface.resized(x, y, x2, y2) {
                Some(resized) => resized,
                None => {
                    self.push_diag(
                        "CGACT",
                        error::recoverable(
                            error::code::IMAGEOP_UNSUPPORTED,
                            "RESIZE result dimensions out of range",
                        ),
                    );
                    return false;
                }
            },
            SurfaceEdit::Scale(_, size, linear, region) => {
                let mut result = match shared {
                    Some(id) => self.frozen_pixels[&id].surface.clone(),
                    None => surface.scaled(size, linear, region, self.config.scale_profile),
                };
                if let Some(file) = cross_file {
                    self.glyph_chains.remove(target);
                    result.set_source_file(file);
                }
                result
            }
            SurfaceEdit::ScaleHundredths(_, size, region) => match shared {
                Some(id) => self.frozen_pixels[&id].surface.clone(),
                None => surface.scaled_hundredths(size, region, self.config.scale_profile),
            },
            SurfaceEdit::Size4(_, size, region, supersample) => match shared {
                Some(id) => self.frozen_pixels[&id].surface.clone(),
                None if supersample => match surface.size4_supersample(size, region) {
                    Some(next) => next,
                    None => return false,
                },
                None => match surface.size4(size, region, self.config.scale_profile) {
                    Some(next) => next,
                    None => return false,
                },
            },
            SurfaceEdit::Mask(mask) => surface.masked(mask),
            SurfaceEdit::Merge(upper, blend) => surface.merged(upper, blend),
            SurfaceEdit::Transform(transform) => surface.transform(transform),
            SurfaceEdit::Repaint(paint, region) => surface.repaint(paint, region),
            SurfaceEdit::Filter(_, region, op) => {
                let (res, new_size, fflag) = surface.apply_cgact_filter(region, op);
                filter_new_size = Some(new_size);
                filter_flag = fflag;
                res
            }
        };
        if let Some(new_size) = filter_new_size {
            self.set_scaled_size(target, new_size);
        }
        let flag = filter_flag.or(flag);
        if solid
            && let crate::FrozenSurface::Fill(fill) = &next
            && fill.canvas == fill.covered
            && fill.source_file.is_none()
        {
            let layer = Rc::make_mut(&mut self.nodes.get_mut(target).expect("surface target").layer);
            layer.fill = Some(fill.rgba);
            if let Some(value) = flag {
                layer.alpha_aware = value;
            }
            self.clear_layer_texts(target);
            return true;
        }
        let id = CopyId(self.next_copy());
        self.frozen_pixels.insert(
            id,
            FrozenVersion {
                owner: target.clone(),
                surface: next,
                tinted_glyph,
            },
        );
        let layer = Rc::make_mut(&mut self.nodes.get_mut(target).expect("surface target").layer);
        if let TextureRef::Asset(key) = &layer.texture {
            layer.alpha_aware |= self.resident_assets.has_alpha_channel(key);
        }
        layer.texture = TextureRef::Snapshot(id);
        layer.fill = None;
        if previous.is_some() && layer.display_rect == previous {
            layer.display_rect = Some(id);
        }
        if let Some(value) = flag {
            layer.alpha_aware = value;
        }
        if let Some((edit, source)) = identity {
            self.image_results.insert(
                target.clone(),
                ImageResult {
                    edit,
                    source,
                    result: id,
                },
            );
        }
        self.clear_layer_texts(target);
        true
    }
}
