use std::rc::Rc;

use crate::HoldKind;
use crate::layer::BlendMode;
use crate::layer::Layer;
use crate::layer::LayerId;
use crate::layer::LayerStatus;
use crate::layer::SizeU32;
use crate::layer::TextureRef;
use crate::op::CopyRegion;
use crate::state::GfxState;
use crate::state::query::viewport_to_size;
use crate::surface::FreezeRefusal;
use crate::surface::composite::Composite;
use crate::surface::composite::CompositeLayerInput;

impl GfxState {
    pub(crate) fn freeze_transition(
        &self,
        layer: &Layer,
        surface: &crate::FrozenSurface,
    ) -> Result<Option<crate::surface::composite::TransitionInput>, ()> {
        let Some(t) = &layer.transition else {
            return Ok(None);
        };
        if t.t >= 256 {
            return Ok(None);
        }
        let (Some(_), Some(tid)) = (t.fade_value(), t.tid.as_ref()) else {
            return Ok(None);
        };
        if !layer.transform.affine.is_default() || self.surfaces.has_deferred_ops(tid) {
            return Err(());
        }
        let mask = self.layer_surface(tid).ok_or(())?;
        let full = |surface: &crate::FrozenSurface| match surface {
            crate::FrozenSurface::Fill(fill) => fill.covered == fill.canvas,
            crate::FrozenSurface::Asset(asset) => asset.is_full(),
        };
        if mask.canvas() != surface.canvas() || !full(surface) || !full(&mask) {
            return Err(());
        }
        Ok(Some(crate::surface::composite::TransitionInput {
            mask,
            t: t.t,
            ta: t.ta,
            layer_a: layer.alpha,
        }))
    }

    pub fn freeze_composite(
        &self,
        source: &LayerId,
        region: CopyRegion,
    ) -> Result<crate::FrozenSurface, FreezeRefusal> {
        let group = self.tree.nodes.get(source).ok_or(FreezeRefusal::NodeMissing)?;
        let screen = self.is_main_group(source);
        let size = if screen {
            if self.windows_state.windows.get(&0).is_some_and(|w| !w.visible) {
                return Err(FreezeRefusal::HiddenWindow);
            }
            viewport_to_size(self.config.viewport)
        } else {
            self.set_canvas_size(source, &group.layer)
        };
        let (x0, y0, x1, y1) = region.resolve(size.width, size.height);
        if x0 < 0 || y0 < 0 || x1 < x0 || y1 < y0 || x1 >= i64::from(size.width) || y1 >= i64::from(size.height) {
            return Err(FreezeRefusal::RegionOutOfBounds);
        }
        let output = SizeU32 {
            width: (x1 - x0 + 1) as u32,
            height: (y1 - y0 + 1) as u32,
        };
        if screen && let Some(overlay) = &self.assets.movie_overlay {
            let mut composite = Composite::new(output, [0, 0, 0, 255]);
            composite
                .push(self.overlay_input(&Self::movie_layer_arc(overlay), (x0, y0))?)
                .ok_or(FreezeRefusal::CompositeRejected)?;
            if let Some(sub) = &self.assets.subtitle_overlay {
                composite
                    .push(self.overlay_input(&Self::subtitle_layer_arc(sub), (x0, y0))?)
                    .ok_or(FreezeRefusal::CompositeRejected)?;
            }
            return composite
                .finish(&group.composite)
                .ok_or(FreezeRefusal::CompositeRejected);
        }
        let clear = if screen { self.config.clear.rgba } else { [0; 4] };

        struct Scope<'a> {
            cache: &'a crate::surface::composite::PendingCache,
            children: std::rc::Rc<[LayerId]>,
            next: usize,
            visible: bool,
            origin: (i64, i64),
            composite: Composite,
        }
        let mut current = Scope {
            cache: &group.composite,
            children: self.child_order(group),
            next: 0,
            visible: false,
            origin: (x0, y0),
            composite: Composite::new(output, clear),
        };
        let mut parents: Vec<(Scope, i64, i64, &Layer)> = Vec::new();
        loop {
            let Some(id) = current.children.get(current.next) else {
                let Some((mut parent, left, top, layer)) = parents.pop() else {
                    break;
                };
                if current.visible {
                    let surface = current
                        .composite
                        .finish(current.cache)
                        .ok_or(FreezeRefusal::CompositeRejected)?;
                    let extent = surface.canvas();
                    let transition = self
                        .freeze_transition(layer, &surface)
                        .ok()
                        .ok_or(FreezeRefusal::TransitionUnsupported)?;
                    parent
                        .composite
                        .push(crate::surface::composite::CompositeLayerInput {
                            surface,
                            extent,
                            x: left,
                            y: top,
                            layer,
                            pixel_alpha: false,
                            filters: self.config.filter,
                            transition,
                        })
                        .ok_or(FreezeRefusal::CompositeRejected)?;
                    parent.visible = true;
                }
                current = parent;
                continue;
            };
            current.next += 1;
            let node = self.tree.nodes.get(id).ok_or(FreezeRefusal::NodeMissing)?;
            let layer = &node.layer;
            if !node.children.is_empty() && !layer.is_group() {
                return Err(FreezeRefusal::NestedNonGroup);
            }
            if !layer.visible || layer.alpha <= 0 || matches!(layer.texture, TextureRef::None) {
                continue;
            }
            let (x, y) = (layer.transform.x, layer.transform.y);
            if layer.status != LayerStatus::Executable
                || layer.blend.engine_effective() != layer.blend
                || (layer.transform.affine.cx != 0.0
                    || layer.transform.affine.cy != 0.0
                    || layer.transform.affine.rx != 0.0
                    || layer.transform.affine.ry != 0.0
                    || layer.transform.affine.has_unimplemented_effect_fields()
                    || !layer.transform.affine.bx.is_finite()
                    || !layer.transform.affine.by.is_finite()
                    || (layer.transform.affine.bx / 10000.0).fract() != 0.0
                    || (layer.transform.affine.by / 10000.0).fract() != 0.0)
                || x.fract() != 0.0
                || y.fract() != 0.0
                || layer.mask.is_some()
                || layer.clip.is_some()
            {
                return Err(FreezeRefusal::ChildNotExecutable);
            }
            let left = (x as i64)
                .checked_sub(current.origin.0)
                .ok_or(FreezeRefusal::ChildOffsetOverflow)?;
            let top = (y as i64)
                .checked_sub(current.origin.1)
                .ok_or(FreezeRefusal::ChildOffsetOverflow)?;
            if layer.is_group() {
                if self.is_main_group(id) {
                    return Err(FreezeRefusal::MainGroupNested);
                }
                if self.surface_has_pending_draws(id) {
                    return Err(FreezeRefusal::GroupPendingText);
                }
                let size = self.set_canvas_size(id, layer);
                if size.width == 0 || size.height == 0 {
                    return Err(FreezeRefusal::GroupCanvasEmpty);
                }
                let child = Scope {
                    cache: &node.composite,
                    children: self.child_order(node),
                    next: 0,
                    visible: false,
                    origin: (0, 0),
                    composite: Composite::new(size, [0; 4]),
                };
                parents.push((current, left, top, layer));
                current = child;
                continue;
            }
            let surface = match self.layer_surface(id) {
                Some(surface) => surface,
                None if self.text.text_pending(id) => {
                    self.materialize_leaf(id).ok_or(FreezeRefusal::ChildTextUnpaintable)?
                }
                None if matches!(layer.texture, TextureRef::SolidBlack1x1) => crate::FrozenFill::new(
                    layer.image_size().unwrap_or(SizeU32 { width: 1, height: 1 }),
                    [0, 0, 0, 255],
                )
                .map(crate::FrozenSurface::Fill)
                .ok_or(FreezeRefusal::CompositeRejected)?,
                None => return Err(FreezeRefusal::ChildNoPixels),
            };
            let extent = if layer.blend == BlendMode::Normal && !matches!(layer.texture, TextureRef::SolidBlack1x1) {
                surface.size()
            } else {
                surface.canvas()
            };
            let transition = self
                .freeze_transition(layer, &surface)
                .ok()
                .ok_or(FreezeRefusal::TransitionUnsupported)?;
            current
                .composite
                .push(crate::surface::composite::CompositeLayerInput {
                    surface,
                    extent,
                    x: left,
                    y: top,
                    layer,
                    pixel_alpha: self.layer_pixel_alpha(layer),
                    filters: self.config.filter,
                    transition,
                })
                .ok_or(FreezeRefusal::CompositeRejected)?;
            current.visible = true;
        }
        if screen && let Some(sub) = &self.assets.subtitle_overlay {
            current
                .composite
                .push(self.overlay_input(&Self::subtitle_layer_arc(sub), (x0, y0))?)
                .ok_or(FreezeRefusal::CompositeRejected)?;
        }
        current
            .composite
            .finish(current.cache)
            .ok_or(FreezeRefusal::CompositeRejected)
    }

    pub fn freeze_frame(
        &mut self,
        source: &LayerId,
    ) -> Result<(Rc<crate::CompositorFrame>, crate::pass::PassTarget), FreezeRefusal> {
        if !self.tree.nodes.contains_key(source) {
            return Err(FreezeRefusal::NodeMissing);
        }
        let screen = self.is_main_group(source);
        if screen {
            if self.windows_state.windows.get(&0).is_some_and(|w| !w.visible) {
                return Err(FreezeRefusal::HiddenWindow);
            }
        } else {
            let layer = &self.tree.nodes[source].layer;
            let size = self.set_canvas_size(source, layer);
            if size.width == 0 || size.height == 0 {
                return Err(FreezeRefusal::GroupCanvasEmpty);
            }
        }
        let mut frame = self.frame();
        let mut frozen: std::collections::BTreeMap<crate::CopyId, crate::FrozenSurface> = frame
            .frozen_pixels
            .iter()
            .map(|(id, surface)| (*id, surface.shared(HoldKind::Snapshot)))
            .collect();
        let mut passes = std::mem::take(&mut frame.passes);
        for pass in &mut passes {
            for op in &mut pass.ops {
                match op {
                    crate::op::Op::Layer(layer) => {
                        if !layer.visible || matches!(layer.texture, TextureRef::None) {
                            continue;
                        }
                        let mut layer = Rc::clone(layer);
                        let (texture, asset_alpha) = self.freeze_rewrite(&layer.texture, &layer.id, &mut frozen)?;
                        let frozen_layer = Rc::make_mut(&mut layer);
                        frozen_layer.texture = texture;
                        frozen_layer.alpha_aware |= asset_alpha;
                        *op = crate::op::Op::Layer(layer);
                    }

                    crate::op::Op::Group(transition_group) => {
                        if self.surface_has_pending_draws(&transition_group.layer.id) {
                            return Err(FreezeRefusal::GroupPendingText);
                        }
                    }

                    crate::op::Op::Transition(transition) => {
                        if !transition.layer.visible {
                            continue;
                        }
                        let mut transition = transition.clone();
                        let own = Rc::clone(&transition.layer);
                        let (texture, asset_alpha) = self.freeze_rewrite(&own.texture, &own.id, &mut frozen)?;
                        let frozen_layer = Rc::make_mut(&mut transition.layer);
                        frozen_layer.texture = texture;
                        frozen_layer.alpha_aware |= asset_alpha;
                        let from_owner = transition.from_layer.clone().unwrap_or_else(|| own.id.clone());
                        let (from, _) = self.freeze_rewrite(&transition.from, &from_owner, &mut frozen)?;
                        transition.from = from;
                        if let Some(to) = &transition.to {
                            let owner = transition
                                .to_layer
                                .clone()
                                .or_else(|| transition.tid.clone())
                                .unwrap_or_else(|| own.id.clone());
                            let (to, _) = self.freeze_rewrite(to, &owner, &mut frozen)?;
                            transition.to = Some(to);
                        }
                        if let Some(base) = &transition.to_base {
                            let owner = transition.tid.clone().unwrap_or_else(|| own.id.clone());
                            let (base, _) = self.freeze_rewrite(base, &owner, &mut frozen)?;
                            transition.to_base = Some(base);
                        }
                        *op = crate::op::Op::Transition(transition);
                    }

                    crate::op::Op::Mask(_) => {}
                }
            }
        }
        let target = if screen {
            crate::pass::PassTarget::Screen
        } else {
            crate::pass::PassTarget::Offscreen(source.clone())
        };
        if !passes.iter().any(|pass| pass.target == target) {
            passes.push(crate::pass::Pass {
                target: target.clone(),
                ops: Vec::new(),
                clear: Some(crate::frame::Clear::explicit([0; 4])),
            });
        }
        frame.passes = passes;
        frame.frozen_pixels = frozen;
        Ok((Rc::new(frame), target))
    }

    fn freeze_rewrite(
        &mut self,
        texture: &TextureRef,
        owner: &LayerId,
        frozen: &mut std::collections::BTreeMap<crate::CopyId, crate::FrozenSurface>,
    ) -> Result<(TextureRef, bool), FreezeRefusal> {
        match texture {
            TextureRef::Asset(key) => {
                let texture = self.freeze_rewrite_snapshot(texture, owner, frozen)?;
                Ok((texture, self.assets.resident_assets.has_alpha_channel(&key[..])))
            }

            TextureRef::Movie { .. } | TextureRef::Snapshot(_) => self
                .freeze_rewrite_snapshot(texture, owner, frozen)
                .map(|texture| (texture, false)),

            TextureRef::SolidBlack1x1 | TextureRef::Offscreen(_) | TextureRef::None => Ok((texture.clone(), false)),
        }
    }

    fn freeze_rewrite_snapshot(
        &mut self,
        texture: &TextureRef,
        owner: &LayerId,
        frozen: &mut std::collections::BTreeMap<crate::CopyId, crate::FrozenSurface>,
    ) -> Result<TextureRef, FreezeRefusal> {
        match texture {
            TextureRef::Asset(_) | TextureRef::Movie { .. } | TextureRef::Snapshot(_) => {
                let pending_group = self
                    .tree
                    .nodes
                    .get(owner)
                    .is_some_and(|node| node.layer.is_group() && self.surface_has_pending_draws(owner));
                if pending_group {
                    return Err(FreezeRefusal::GroupPendingText);
                }
                let surface = self
                    .layer_surface(owner)
                    .or_else(|| {
                        self.text
                            .text_pending(owner)
                            .then(|| self.materialize_leaf(owner))
                            .flatten()
                    })
                    .ok_or(FreezeRefusal::ChildNoPixels)?;
                let id = crate::CopyId(self.surfaces.next_copy());
                frozen.insert(id, surface);
                Ok(TextureRef::Snapshot(id))
            }

            TextureRef::SolidBlack1x1 | TextureRef::Offscreen(_) | TextureRef::None => Ok(texture.clone()),
        }
    }

    fn overlay_input<'a>(
        &self,
        layer: &'a Rc<Layer>,
        origin: (i64, i64),
    ) -> Result<CompositeLayerInput<'a>, FreezeRefusal> {
        let TextureRef::Asset(key) = &layer.texture else {
            return Err(FreezeRefusal::OverlayNotReady);
        };
        let surface = match self.resident_asset(&key[..], HoldKind::Snapshot) {
            Some(asset) => crate::FrozenSurface::Asset(asset),
            None if self.assets.resident_assets.is_missing(&key[..]) => {
                crate::FrozenFill::new(SizeU32 { width: 1, height: 1 }, [128, 128, 128, 0])
                    .map(crate::FrozenSurface::Fill)
                    .ok_or(FreezeRefusal::CompositeRejected)?
            }
            None => return Err(FreezeRefusal::OverlayNotReady),
        };
        Ok(CompositeLayerInput {
            extent: layer.image_size().unwrap_or_else(|| surface.size()),
            x: layer.transform.x as i64 - origin.0,
            y: layer.transform.y as i64 - origin.1,
            layer,
            pixel_alpha: self.layer_pixel_alpha(layer),
            filters: self.config.filter,
            transition: None,
            surface,
        })
    }
}
