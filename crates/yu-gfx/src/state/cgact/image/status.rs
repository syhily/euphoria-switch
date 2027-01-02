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

impl GfxState {
    pub(crate) fn compute_image_op_status(
        &mut self,
        input: &ImageOpInput<'_>,
        target: &Option<LayerId>,
        _explicit_target: bool,
    ) -> Option<OpStatus> {
        let action = &input.action;
        let source = &input.source;
        let set = input.set.as_ref().and_then(EngineValue::as_int);
        let (sx, sy, x, y, x2, y2) = (input.sx, input.sy, input.x, input.y, input.x2, input.y2);
        let has_region = x.is_some() || y.is_some() || x2.is_some() || y2.is_some();

        let status = if matches!(
            action,
            ImageAction::RectPaint | ImageAction::RectPaint2 | ImageAction::RectPaint3
        ) {
            let ok_node = self.tree.nodes.get(source).is_some_and(|node| {
                matches!(
                    node.layer.texture,
                    TextureRef::Asset(_)
                        | TextureRef::SolidBlack1x1
                        | TextureRef::Snapshot(_)
                        | TextureRef::Movie { .. }
                ) && node.layer.texture_status == LayerStatus::Executable
            });
            if ok_node {
                OpStatus::Executable
            } else {
                OpStatus::Unimplemented("gfx.imageop.target.unsupported")
            }
        } else if let Some(transform) = crate::surface::PixelTransform::from_action(action) {
            let full_in_place = !has_region && target.as_ref() == Some(source);
            if full_in_place {
                match self
                    .tree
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
                            self.tree.next_texture_seq();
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
            } else {
                match self.tree.nodes.get(source) {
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
        } else if action.is_scale() {
            match (sx, sy) {
                (Some(w), Some(h)) if w > 0.0 && h > 0.0 => match self.tree.nodes.get(source) {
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
            if input.target.is_none()
                && matches!(
                    action,
                    ImageAction::Merge | ImageAction::Merge2 | ImageAction::Other("xor" | "and")
                )
            {
                return Some(OpStatus::Unimplemented("gfx.imageop.merge.id2.required"));
            }
            let upper = self.tree.nodes.get(source);
            match (upper, target.as_ref().and_then(|t| self.tree.nodes.get(t))) {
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
            if action.is_trim() && input.set.is_some() && set.is_none() {
                OpStatus::Unimplemented("gfx.imageop.set.type")
            } else if matches!(action, ImageAction::Other(n) if *n == "mosaic") && has_region {
                OpStatus::Unimplemented("gfx.imageop.mosaic.region.rejected")
            } else {
                match self.tree.nodes.get(source) {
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
    pub(crate) fn reject_cgact_frontend_args(&mut self, input: &ImageOpInput<'_>) -> bool {
        let action = &input.action;
        let set = input.set.as_ref().and_then(EngineValue::as_int);
        let has_region = [input.x, input.y, input.x2, input.y2].iter().any(Option::is_some);
        let range_0_256 = matches!(
            action,
            ImageAction::Other(n)
                if matches!(
                    *n,
                    "saido" | "akarusa" | "mono" | "mosaic" | "blur" | "blur2" | "blur3" | "blur4"
                )
        );
        let range_0_24bit = matches!(action, ImageAction::Other("meido" | "sepia"))
            && set.is_some_and(|v| !(0..=0xffffff).contains(&v));
        let range_0_1 = matches!(
            action,
            ImageAction::Vertical | ImageAction::Horizontal | ImageAction::Reverse
        ) && set.is_some_and(|v| !(0..=1).contains(&v));
        let trim_bad = action.is_trim() && set.is_some_and(|v| !(0..=15).contains(&v));
        if (range_0_256 && set.is_some_and(|v| !(0..=256).contains(&v))) || range_0_24bit || range_0_1 || trim_bad {
            self.push_diag(
                "CGACT",
                crate::error::recoverable(
                    code::IMAGEOP_UNSUPPORTED,
                    "CGACT SET out of range: engine reports error 0x18a88 (101000) and returns -1",
                ),
            );
            return true;
        }
        if matches!(action, ImageAction::Other(n) if *n == "mosaic") && has_region {
            self.push_diag(
                "CGACT",
                crate::error::recoverable(
                    code::IMAGEOP_UNSUPPORTED,
                    "MOSAIC with region parameters: engine reports error 0x18ba3 (101283) and returns -1",
                ),
            );
            return true;
        }
        let target_is_source = input.target.is_none();
        if target_is_source
            && matches!(
                action,
                ImageAction::Merge | ImageAction::Merge2 | ImageAction::Other("xor" | "and")
            )
        {
            self.push_diag(
                "CGACT",
                crate::error::recoverable(
                    code::IMAGEOP_UNSUPPORTED,
                    "action requires ID2 target: engine reports error 0x18bb2 (101298) and returns -1",
                ),
            );
            return true;
        }
        false
    }
}
