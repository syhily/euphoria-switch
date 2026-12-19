use crate::error::code;
use crate::layer::EngineValue;
use crate::layer::LayerId;
use crate::layer::LayerStatus;
use crate::layer::TextureRef;
use crate::op::ImageAction;
use crate::op::ImageOpInput;
use crate::op::OpStatus;
use crate::state::GfxState;
use crate::state::cg::SurfaceEdit;
use crate::state::cg::rect_paint_precheck;

impl GfxState {
    pub(crate) fn compute_image_op_status(
        &mut self,
        input: &ImageOpInput<'_>,
        target: &Option<LayerId>,
        explicit_target: bool,
    ) -> Option<OpStatus> {
        let action = &input.action;
        let source = &input.source;
        let set = &input.set;
        let set2 = &input.set2;
        let set_str = &input.set_str;
        let (sx, sy, x, y, x2, y2) = (input.sx, input.sy, input.x, input.y, input.x2, input.y2);
        let status = if matches!(
            action,
            ImageAction::RectPaint | ImageAction::RectPaint2 | ImageAction::RectPaint3
        ) {
            if explicit_target && target.as_ref() != Some(source) {
                OpStatus::Unimplemented("gfx.imageop.id2.unsupported")
            } else {
                match rect_paint_precheck(self.nodes.get(source), set, set2, set_str, sx, sy) {
                    Ok(()) => OpStatus::Executable,
                    Err(reason) => OpStatus::Unimplemented(reason),
                }
            }
        } else if let Some(transform) = crate::surface::PixelTransform::from_action(action) {
            if explicit_target && target.as_ref() != Some(source) {
                OpStatus::Unimplemented("gfx.imageop.id2.unsupported")
            } else if x.is_some() || y.is_some() || x2.is_some() || y2.is_some() {
                OpStatus::Unimplemented("gfx.imageop.region.unsupported")
            } else {
                match self
                    .nodes
                    .get(source)
                    .map(|n| (&n.layer.texture, n.layer.texture_status))
                {
                    Some((
                        texture @ (TextureRef::Snapshot(_) | TextureRef::Asset(_) | TextureRef::SolidBlack1x1),
                        LayerStatus::Executable,
                    )) => {
                        let snapshot = matches!(texture, TextureRef::Snapshot(_));
                        if self.update_surface(source, None, SurfaceEdit::Transform(transform)) {
                            self.next_texture_seq();
                            return None;
                        }
                        if snapshot {
                            OpStatus::Unimplemented("gfx.imageop.copy_source.unsupported")
                        } else {
                            OpStatus::Executable
                        }
                    }
                    Some((TextureRef::Movie { .. }, LayerStatus::Executable)) => OpStatus::Executable,
                    _ => OpStatus::Unimplemented("gfx.imageop.copy_source.unsupported"),
                }
            }
        } else if action.is_scale() {
            match (sx, sy) {
                (Some(w), Some(h)) if w > 0.0 && h > 0.0 => match self.nodes.get(source) {
                    Some(n)
                        if matches!(
                            n.layer.texture,
                            TextureRef::Asset(_)
                                | TextureRef::Snapshot(_)
                                | TextureRef::SolidBlack1x1
                                | TextureRef::Movie { .. }
                        ) && n.layer.texture_status == LayerStatus::Executable =>
                    {
                        OpStatus::Executable
                    }
                    _ => OpStatus::Unimplemented("gfx.imageop.copy_source.unsupported"),
                },
                _ => OpStatus::Unimplemented("gfx.imageop.size.missing"),
            }
        } else if action.is_layer_composite() {
            let upper = self.nodes.get(source);
            match (upper, target.as_ref().and_then(|t| self.nodes.get(t))) {
                (Some(upper), Some(lower))
                    if lower.layer.texture_status == LayerStatus::Executable
                        && upper.layer.texture_status == LayerStatus::Executable
                        && matches!(
                            lower.layer.texture,
                            TextureRef::Asset(_)
                                | TextureRef::Snapshot(_)
                                | TextureRef::SolidBlack1x1
                                | TextureRef::Movie { .. }
                        )
                        && matches!(
                            upper.layer.texture,
                            TextureRef::Asset(_)
                                | TextureRef::Snapshot(_)
                                | TextureRef::SolidBlack1x1
                                | TextureRef::Movie { .. }
                        ) =>
                {
                    OpStatus::Executable
                }
                _ => OpStatus::Unimplemented("gfx.imageop.copy_source.unsupported"),
            }
        } else if action.is_in_place_filter() {
            let trim_mask = if action.is_trim() {
                set.as_ref().and_then(EngineValue::as_int)
            } else {
                None
            };
            if explicit_target && target.as_ref() != Some(source) && !action.is_in_place_filter() {
                OpStatus::Unimplemented("gfx.imageop.id2.unsupported")
            } else if action.is_trim() && set.is_some() && trim_mask.is_none() {
                OpStatus::Unimplemented("gfx.imageop.set.type")
            } else if action.is_trim() && trim_mask.is_some_and(|v| !(0..=15).contains(&v)) {
                OpStatus::Unimplemented("gfx.imageop.set.range")
            } else if (x.is_some() || y.is_some() || x2.is_some() || y2.is_some()) && !action.is_resize() {
                OpStatus::Unimplemented("gfx.imageop.region.unsupported")
            } else {
                match self.nodes.get(source) {
                    Some(n)
                        if matches!(
                            n.layer.texture,
                            TextureRef::Asset(_)
                                | TextureRef::Snapshot(_)
                                | TextureRef::SolidBlack1x1
                                | TextureRef::Movie { .. }
                        ) && n.layer.texture_status == LayerStatus::Executable =>
                    {
                        OpStatus::Executable
                    }
                    _ => OpStatus::Unimplemented("gfx.imageop.copy_source.unsupported"),
                }
            }
        } else {
            OpStatus::Unimplemented(code::IMAGEOP_UNSUPPORTED)
        };
        Some(status)
    }
}
