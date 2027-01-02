use std::rc::Rc;

use crate::HoldKind;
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
use crate::state::resident::command_op;
use crate::state::resident::edit_source;
use crate::surface::cgact_filter::CgactFilterOp;
use crate::surface::session::SurfaceInput;
use crate::surface::session::SurfaceOutcome;

enum InputSurface {
    Ready(Option<crate::FrozenSurface>),
    Abort,
    Handled,
}

type AppliedEdit = (crate::FrozenSurface, Option<SizeU32>, Option<bool>);

impl GfxState {
    pub(crate) fn update_surface(&mut self, target: &LayerId, flag: Option<bool>, edit: SurfaceEdit<'_>) -> bool {
        let baked_texts = !self.text.text_pending(target);
        let Some(layer) = self.tree.layer(target) else {
            return false;
        };
        if matches!(&edit, SurfaceEdit::Filter(_, _, CgactFilterOp::Trim(_)))
            && self.surfaces.resident_version(target).is_none()
        {
            let Some(leaf) = self.layer_surface(target) else {
                return false;
            };
            self.catch_up.catch_up_counters.bump_attempt();
            self.install_resident(target, Rc::new(leaf));
        }
        if layer.texture_status != LayerStatus::Executable {
            return false;
        }
        let layer_texture = layer.texture.clone();
        let solid = matches!(layer_texture, TextureRef::SolidBlack1x1);
        let previous = match layer_texture {
            TextureRef::Snapshot(id) if self.surfaces.frozen_surface(id).is_some() => Some(id),
            TextureRef::Snapshot(_) | TextureRef::Offscreen(_) => {
                return false;
            }
            TextureRef::Movie { .. } => None,
            _ => None,
        };
        let surface = match self.edit_input_surface(target, previous, solid, &edit) {
            InputSurface::Ready(Some(surface)) => surface,
            InputSurface::Ready(None) | InputSurface::Abort => return false,
            InputSurface::Handled => return true,
        };
        let canvas = surface.canvas();
        if matches!(edit, SurfaceEdit::Meido(_)) && !surface.can_tint_glyph() {
            return false;
        }
        if matches!(&edit, SurfaceEdit::Mask(_, mask) if mask.canvas() != canvas) {
            return false;
        }
        if u64::from(canvas.width) * u64::from(canvas.height) > 128 * 1024 * 1024 / 4 {
            return false;
        }
        let cross_file = match edit {
            SurfaceEdit::Scale(input, ..) | SurfaceEdit::ScaleHundredths(input, ..) if input != target => {
                Some(match &layer_texture {
                    TextureRef::Asset(key) => Some(std::rc::Rc::<[u8]>::from(&key[..])),
                    TextureRef::Snapshot(id) => {
                        self.surfaces.frozen_surface(*id).and_then(|s| s.source_file().cloned())
                    }
                    _ => None,
                })
            }
            _ => None,
        };
        let tinted_glyph = match edit {
            SurfaceEdit::Meido(_) => true,
            SurfaceEdit::Scale(input, ..) if input == target => previous
                .and_then(|id| self.surfaces.frozen_pixels.get(&id))
                .is_some_and(|version| version.tinted_glyph),
            _ => false,
        };

        let identity = Self::scale_identity(&edit)
            .filter(|_| matches!(surface, crate::FrozenSurface::Asset(_)))
            .map(|key| {
                let source = match &edit {
                    SurfaceEdit::Scale(input, ..)
                    | SurfaceEdit::ScaleHundredths(input, ..)
                    | SurfaceEdit::Size4(input, ..) => self.tree.nodes.get(*input).map(|n| n.layer.texture.clone()),
                    _ => None,
                };
                (key, source)
            })
            .and_then(|(key, source)| source.map(|source| (key, source)));
        if let Some((key, ref source)) = identity {
            let current = self.catch_up.image_results.get(target);
            if current.is_some_and(|last| {
                last.edit == key
                    && last.source == *source
                    && matches!(self.tree.nodes.get(target).map(|n| &n.layer.texture), Some(TextureRef::Snapshot(id)) if *id == last.result)
            }) {
                if let Some(value) = flag
                    && let Some(node) = self.tree.nodes.get_mut(target) {
                        Rc::make_mut(&mut node.layer).alpha_aware = value;
                    }
                return true;
            }
        }
        let shared = identity.as_ref().and_then(|(key, source)| {
            self.catch_up
                .image_results
                .values()
                .find(|result| result.edit == *key && result.source == *source)
                .map(|result| result.result)
                .filter(|id| Some(*id) != previous && self.surfaces.frozen_pixels.contains_key(id))
        });
        let rotation_source = match &edit {
            SurfaceEdit::Rotation(input, ..) => self.layer_surface(input),
            _ => None,
        };
        let _ = previous;
        let command = self.surface_command(target, command_op(&edit), edit_source(&edit));
        let mut inputs = vec![SurfaceInput::Surface(Rc::new(surface.clone()))];
        match &edit {
            SurfaceEdit::Merge(_, upper, _) | SurfaceEdit::Mask(_, upper) => {
                inputs.push(SurfaceInput::Surface(Rc::new((*upper).clone())));
            }
            SurfaceEdit::Rotation(..) => {
                if let Some(source) = rotation_source.as_ref() {
                    inputs.push(SurfaceInput::Surface(Rc::new(source.clone())));
                }
            }
            _ => {}
        }
        let (next, filter_new_size, filter_flag) = match self.surfaces.execute_surface(&command, &inputs) {
            SurfaceOutcome::Gpu(gpu) => {
                let new_size = matches!(edit, SurfaceEdit::Filter(..)).then_some(gpu.surface.canvas());
                ((*gpu.surface).clone(), new_size, gpu.alpha_aware)
            }
            SurfaceOutcome::Cpu => {
                let started = std::time::Instant::now();
                let parts = self.apply_surface_edit(target, surface, &edit, shared, cross_file, rotation_source);
                self.surfaces.note_kernel(command.op.kind(), started);
                if self.drain_readback_failure("CGACT") {
                    return false;
                }
                match parts {
                    Some(parts) => parts,
                    None => return false,
                }
            }
        };
        if let Some(new_size) = filter_new_size {
            self.tree.set_scaled_size(target, new_size);
        }
        let flag = filter_flag.or(flag);
        if solid
            && let crate::FrozenSurface::Fill(fill) = &next
            && fill.canvas == fill.covered
            && fill.source_file.is_none()
        {
            let layer = Rc::make_mut(&mut self.tree.nodes.get_mut(target).expect("surface target").layer);
            layer.fill = Some(fill.rgba);
            if let Some(value) = flag {
                layer.alpha_aware = value;
            }
            if baked_texts {
                self.clear_layer_texts(target);
            }
            return true;
        }
        let id = CopyId(self.surfaces.next_copy());
        self.publish_surface(command, id, Rc::new(next.shared(HoldKind::Snapshot)));
        self.surfaces.frozen_pixels.insert(
            id,
            FrozenVersion {
                owner: target.clone(),
                surface: next,
                tinted_glyph,
            },
        );
        let asset_alpha = match &self.tree.nodes.get(target).expect("surface target").layer.texture {
            TextureRef::Asset(key) => {
                let key = key.clone();
                if !self.assets.resident_assets.has_alpha_channel(&key) {
                    self.resident_asset(&key, HoldKind::Cache);
                }
                self.assets.resident_assets.has_alpha_channel(&key)
            }
            _ => false,
        };
        let layer = Rc::make_mut(&mut self.tree.nodes.get_mut(target).expect("surface target").layer);
        layer.alpha_aware |= asset_alpha;
        layer.texture = TextureRef::Snapshot(id);
        layer.fill = None;
        if previous.is_some() && layer.display_rect == previous {
            layer.display_rect = Some(id);
        }
        if let Some(value) = flag {
            layer.alpha_aware = value;
        }
        if let Some((edit, source)) = identity {
            self.catch_up.image_results.insert(
                target.clone(),
                ImageResult {
                    edit,
                    source,
                    result: id,
                },
            );
        }
        if baked_texts {
            self.clear_layer_texts(target);
        }
        true
    }

    fn edit_input_surface(
        &mut self,
        target: &LayerId,
        previous: Option<CopyId>,
        solid: bool,
        edit: &SurfaceEdit<'_>,
    ) -> InputSurface {
        let surface = match (previous, solid, edit) {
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
            ) => self.layer_surface_with(input, Some(edit)),
            (_, _, SurfaceEdit::Meido(_)) => match self.freeze_glyph_input(target, CopyRegion::Full) {
                Ok(surface) => surface,
                Err(()) if self.layer_surface(target).is_some() => return InputSurface::Abort,
                Err(()) => {
                    self.push_diag(
                        "CGACT",
                        error::recoverable(
                            error::code::TEXTURE_MISSING,
                            format!("MEIDO could not freeze `{}`", target.display()),
                        ),
                    );
                    return InputSurface::Handled;
                }
            },
            (_, _, SurfaceEdit::Draw(_) | SurfaceEdit::Text(..) | SurfaceEdit::Merge(..)) => {
                self.layer_surface_with(target, Some(edit))
            }
            (_, _, SurfaceEdit::Mask(..)) => self.layer_surface_with(target, Some(edit)),
            (Some(id), _, _) => self
                .surfaces
                .frozen_surface(id)
                .map(|surface| surface.shared(HoldKind::Snapshot)),
            (_, true, SurfaceEdit::Repaint(_, None)) => {
                let layer = self.tree.layer(target).expect("checked above");
                crate::FrozenFill::new(
                    layer.image_size().unwrap_or(SizeU32 { width: 1, height: 1 }),
                    layer.fill.unwrap_or_default(),
                )
                .map(crate::FrozenSurface::Fill)
            }
            _ => self.layer_surface_with(target, Some(edit)),
        };
        InputSurface::Ready(surface)
    }

    fn apply_surface_edit(
        &mut self,
        target: &LayerId,
        surface: crate::FrozenSurface,
        edit: &SurfaceEdit<'_>,
        shared: Option<CopyId>,
        cross_file: Option<Option<std::rc::Rc<[u8]>>>,
        rotation_source: Option<crate::FrozenSurface>,
    ) -> Option<AppliedEdit> {
        let mut filter_new_size = None;
        let mut filter_flag = None;
        let next = match edit {
            SurfaceEdit::PageClear => surface,
            SurfaceEdit::Meido(gain) => surface.tint_glyph(*gain),
            SurfaceEdit::Draw(paint) | SurfaceEdit::Text(_, paint) => {
                surface.edit_pixels(|dst| paint(&mut dst.rgba, dst.width, dst.height))
            }
            SurfaceEdit::Rotation(_, degrees, reuse) => surface.rotated(&rotation_source?, *degrees, *reuse),
            SurfaceEdit::Resize(_, x, y, x2, y2) => match surface.resized(*x, *y, *x2, *y2) {
                Some(resized) => resized,
                None => {
                    self.push_diag(
                        "CGACT",
                        error::recoverable(
                            error::code::IMAGEOP_UNSUPPORTED,
                            "RESIZE result dimensions out of range",
                        ),
                    );
                    return None;
                }
            },
            SurfaceEdit::Scale(_, size, linear, region) => {
                let mut result = match shared {
                    Some(id) => self.surfaces.frozen_pixels[&id].surface.clone(),
                    None => surface.scaled(*size, *linear, *region, self.config.scale_profile),
                };
                if let Some(file) = cross_file {
                    self.text.glyph_chains.remove(target);
                    result.set_source_file(file);
                }
                result
            }
            SurfaceEdit::ScaleHundredths(_, size, region) => match shared {
                Some(id) => self.surfaces.frozen_pixels[&id].surface.clone(),
                None => surface.scaled_hundredths(*size, *region, self.config.scale_profile),
            },
            SurfaceEdit::Size4(_, size, region, supersample) => match shared {
                Some(id) => self.surfaces.frozen_pixels[&id].surface.clone(),
                None if *supersample => surface.size4_supersample(*size, *region)?,
                None => surface.size4(*size, *region, self.config.scale_profile)?,
            },
            SurfaceEdit::Mask(_, mask) => surface.masked(mask),
            SurfaceEdit::Merge(_, upper, blend) => surface.merged(upper, *blend),
            SurfaceEdit::Transform(transform) => surface.transform(*transform),
            SurfaceEdit::Repaint(paint, region) => surface.repaint(*paint, *region),
            SurfaceEdit::Filter(_, region, op) => {
                let (res, new_size, fflag) = surface.apply_cgact_filter(*region, *op);
                filter_new_size = Some(new_size);
                filter_flag = fflag;
                res
            }
        };
        Some((next, filter_new_size, filter_flag))
    }
}
