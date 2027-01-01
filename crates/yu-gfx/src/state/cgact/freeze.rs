use std::rc::Rc;

use crate::layer::BlendMode;
use crate::layer::Layer;
use crate::layer::LayerId;
use crate::layer::LayerStatus;
use crate::layer::SizeU32;
use crate::layer::TextureRef;
use crate::op::CopyRegion;
use crate::state::GfxState;
use crate::state::query::viewport_to_size;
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
        if !layer.transform.affine.is_default() || self.has_deferred_ops(tid) {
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

    pub fn freeze_composite(&self, source: &LayerId, region: CopyRegion) -> Option<crate::FrozenSurface> {
        let group = self.nodes.get(source)?;
        let screen = self.is_main_group(source);
        let size = if screen {
            if self.windows.get(&0).is_some_and(|w| !w.visible) {
                return None;
            }
            viewport_to_size(self.config.viewport)
        } else {
            self.set_canvas_size(source, &group.layer)
        };
        let (x0, y0, x1, y1) = region.resolve(size.width, size.height);
        if x0 < 0 || y0 < 0 || x1 < x0 || y1 < y0 || x1 >= i64::from(size.width) || y1 >= i64::from(size.height) {
            return None;
        }
        let output = SizeU32 {
            width: (x1 - x0 + 1) as u32,
            height: (y1 - y0 + 1) as u32,
        };
        if screen && let Some(overlay) = &self.movie_overlay {
            let mut composite = Composite::new(output, [0, 0, 0, 255]);
            composite.push(self.overlay_input(&Self::movie_layer_arc(overlay), (x0, y0))?)?;
            if let Some(sub) = &self.subtitle_overlay {
                composite.push(self.overlay_input(&Self::subtitle_layer_arc(sub), (x0, y0))?)?;
            }
            return composite.finish(&group.composite);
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
                    let surface = current.composite.finish(current.cache)?;
                    let extent = surface.canvas();
                    let transition = self.freeze_transition(layer, &surface).ok()?;
                    parent.composite.push(crate::surface::composite::CompositeLayerInput {
                        surface,
                        extent,
                        x: left,
                        y: top,
                        layer,
                        pixel_alpha: false,
                        filters: self.config.filter,
                        transition,
                    })?;
                    parent.visible = true;
                }
                current = parent;
                continue;
            };
            current.next += 1;
            let node = self.nodes.get(id)?;
            let layer = &node.layer;
            if !node.children.is_empty() && !layer.is_group() {
                return None;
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
                return None;
            }
            let left = (x as i64).checked_sub(current.origin.0)?;
            let top = (y as i64).checked_sub(current.origin.1)?;
            if layer.is_group() {
                if self.is_main_group(id) || self.surface_has_pending_draws(id) {
                    return None;
                }
                let size = self.set_canvas_size(id, layer);
                if size.width == 0 || size.height == 0 {
                    return None;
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
                None if self.text_pending(id) => self.materialize_leaf(id)?,
                None if matches!(layer.texture, TextureRef::SolidBlack1x1) => crate::FrozenFill::new(
                    layer.image_size().unwrap_or(SizeU32 { width: 1, height: 1 }),
                    [0, 0, 0, 255],
                )
                .map(crate::FrozenSurface::Fill)?,
                None => return None,
            };
            let extent = if layer.blend == BlendMode::Normal && !matches!(layer.texture, TextureRef::SolidBlack1x1) {
                surface.size()
            } else {
                surface.canvas()
            };
            let transition = self.freeze_transition(layer, &surface).ok()?;
            current.composite.push(crate::surface::composite::CompositeLayerInput {
                surface,
                extent,
                x: left,
                y: top,
                layer,
                pixel_alpha: self.layer_pixel_alpha(layer),
                filters: self.config.filter,
                transition,
            })?;
            current.visible = true;
        }
        if screen && let Some(sub) = &self.subtitle_overlay {
            current
                .composite
                .push(self.overlay_input(&Self::subtitle_layer_arc(sub), (x0, y0))?)?;
        }
        current.composite.finish(current.cache)
    }

    fn overlay_input<'a>(&self, layer: &'a Rc<Layer>, origin: (i64, i64)) -> Option<CompositeLayerInput<'a>> {
        let TextureRef::Asset(key) = &layer.texture else {
            return None;
        };
        let surface = match self.resident_asset(&key[..]) {
            Some(asset) => crate::FrozenSurface::Asset(asset),
            None if self.resident_assets.is_missing(&key[..]) => {
                crate::FrozenFill::new(SizeU32 { width: 1, height: 1 }, [128, 128, 128, 0])
                    .map(crate::FrozenSurface::Fill)?
            }
            None => return None,
        };
        Some(CompositeLayerInput {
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
