mod prepare;
mod status;

use std::rc::Rc;

use crate::error;
use crate::layer::EngineValue;
use crate::layer::SizeU32;
use crate::op::ImageAction;
use crate::op::ImageOpInput;
use crate::op::OpStatus;
use crate::state::GfxState;
use crate::state::cg::SurfaceEdit;
use crate::state::paint_flag;
use crate::state::region_covers_whole;
use crate::surface::cgact_filter::CgactFilterOp;

impl GfxState {
    pub fn cgact_image(&mut self, input: ImageOpInput<'_>) {
        if self.reject_cgact_frontend_args(&input) {
            return;
        }
        self.retry_deferred_ops();
        if self.prepare_cgact_image_target(&input).is_none() {
            return;
        }
        let waits = self.surfaces.has_deferred_ops(&input.source)
            || input
                .target
                .as_ref()
                .is_some_and(|dest| !self.tree.nodes.contains_key(dest) || self.surfaces.has_deferred_ops(dest));
        if waits {
            if let Some(dest) = input
                .target
                .as_ref()
                .filter(|dest| !self.tree.nodes.contains_key(*dest))
            {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!(
                            "image op `{}` waits for its target `{}` to exist and retries when it is created",
                            input.name,
                            dest.display()
                        ),
                    ),
                );
            }
            self.defer_image(&input);
            return;
        }
        let action = input.action.clone();
        let source = &input.source;
        let target = input.target.clone();
        let set = input.set.clone();
        let set2 = input.set2.clone();
        let set_str = input.set_str.clone();
        let name = input.name;
        let (sx, sy, region_from_fixed) = (input.sx, input.sy, input.region_from_fixed);
        let (x, y, x2, y2) = (input.x, input.y, input.x2, input.y2);
        let whole_size = target
            .as_ref()
            .and_then(|t| self.tree.nodes.get(t))
            .and_then(|n| n.layer.image_size())
            .or_else(|| self.tree.nodes.get(source).and_then(|n| n.layer.image_size()));
        let region_whole = region_covers_whole(whole_size, x, y, x2, y2);
        let explicit_target = target.is_some();
        let target = target.or_else(|| Some(source.clone()));
        let Some(()) = self.try_fast_rotation(&input, &target) else {
            return;
        };

        let Some(status) = self.compute_image_op_status(&input, &target, explicit_target) else {
            return;
        };

        let executable = status == OpStatus::Executable;
        self.tree.next_texture_seq();

        let alpha_aware = self
            .tree
            .nodes
            .get(source)
            .is_some_and(|node| self.layer_pixel_alpha(&node.layer));

        let source_layer_alpha = self.tree.nodes.get(source).map_or(256, |n| n.layer.alpha);

        let target_layer_alpha = target
            .as_ref()
            .or(Some(source))
            .and_then(|id| self.tree.nodes.get(id))
            .map_or(256, |n| n.layer.alpha);

        let scaled_size = sx
            .zip(sy)
            .filter(|_| executable && action.is_scale())
            .map(|(w, h)| SizeU32 {
                width: w.round() as u32,
                height: h.round() as u32,
            });
        let scale_source_alpha = if action.is_scale() && target.as_ref() != Some(source) {
            Some(alpha_aware)
        } else {
            None
        };
        let source_flag7e = self
            .tree
            .nodes
            .get(source)
            .is_some_and(|node| self.layer_pixel_alpha(&node.layer));
        if executable {
            if matches!(action, ImageAction::Merge | ImageAction::Merge2)
                && [sx, sy].iter().all(Option::is_none)
                && set.is_none()
                && set2.is_none()
                && set_str.is_none()
                && let (Some(dest), Some(upper)) = (target.as_ref(), self.layer_surface(source))
            {
                let blend = crate::surface::merge::Blend {
                    second: action == ImageAction::Merge2,
                    offset: (
                        x.unwrap_or_default().round() as i64,
                        y.unwrap_or_default().round() as i64,
                    ),
                    src_alpha: source_layer_alpha.clamp(0, 256) as u32,
                    dst_alpha: target_layer_alpha.clamp(0, 256) as u32,
                };
                if self.update_surface(dest, Some(true), SurfaceEdit::Merge(source, &upper, blend)) {
                    self.text.glyph_chains.remove(dest);
                    return;
                }
            }
            if let (Some(size), Some(dest)) = (scaled_size, target.as_ref()) {
                let region = match (x, y, x2, y2) {
                    (Some(x), Some(y), Some(x2), Some(y2)) if x <= x2 && y <= y2 => {
                        let coords = [x, y, x2, y2];
                        coords
                            .iter()
                            .all(|&v| f64::from(v as i32) == v)
                            .then(|| coords.map(|v| v as i32))
                    }
                    _ => None,
                };
                if let Some(source) = self.layer_surface_size(source) {
                    let skipped = match action {
                        ImageAction::SizeBox => source.width / size.width == 0,
                        ImageAction::SizeSupersample => size.width > source.width || size.height > source.height,
                        _ => false,
                    };
                    if skipped {
                        self.tree.next_texture_seq();
                        return;
                    }
                }

                let hundredths = (region.is_none() && region_from_fixed)
                    .then_some([x, y, x2, y2])
                    .filter(|coords| coords.iter().all(Option::is_some))
                    .map(|coords| coords.map(|v| (v.unwrap_or_default() * 100.0).round() as i64))
                    .filter(|[left, top, right, bottom]| left <= right && top <= bottom);
                let edit = match action {
                    ImageAction::SizeBox => SurfaceEdit::Size4(source, size, region, false),
                    ImageAction::SizeSupersample => SurfaceEdit::Size4(source, size, region, true),
                    _ => {
                        if let Some(hundredths) = hundredths {
                            SurfaceEdit::ScaleHundredths(source, size, hundredths)
                        } else {
                            SurfaceEdit::Scale(source, size, action.is_bilinear_scale(), region)
                        }
                    }
                };
                if matches!(
                    action,
                    ImageAction::SizeNearest
                        | ImageAction::SizeBilinear
                        | ImageAction::SizeBox
                        | ImageAction::SizeSupersample
                ) && (region.is_some() || hundredths.is_some() || [x, y, x2, y2].iter().all(Option::is_none))
                    && (1..=8192).contains(&size.width)
                    && (1..=8192).contains(&size.height)
                    && size.width * size.height <= 128 * 1024 * 1024 / 4
                    && self.update_surface(dest, scale_source_alpha, edit)
                {
                    self.tree.set_scaled_size(dest, size);
                    return;
                }
            }
            if action == ImageAction::Resize
                && let Some(dest) = target.as_ref()
            {
                let full = self
                    .layer_surface(source)
                    .map_or((0, 0), |s| (i64::from(s.canvas().width), i64::from(s.canvas().height)));
                let rx = x.unwrap_or(0.0).round() as i64;
                let ry = y.unwrap_or(0.0).round() as i64;
                let rx2 = x2.map_or(full.0 - 1, |v| v.round() as i64);
                let ry2 = y2.map_or(full.1 - 1, |v| v.round() as i64);
                if self.update_surface(dest, None, SurfaceEdit::Resize(source, rx, ry, rx2, ry2)) {
                    if let Some(size) = self.layer_surface(dest).map(|surface| surface.canvas()) {
                        self.tree.set_scaled_size(dest, size);
                    }
                    if let Some(node) = self.tree.nodes.get_mut(dest) {
                        Rc::make_mut(&mut node.layer).alpha_aware = true;
                    }
                    self.text.glyph_chains.remove(dest);
                    self.tree.next_texture_seq();
                    return;
                }
            }
            let has_region_args = [x, y, x2, y2].iter().any(Option::is_some);
            let cross_target = target.as_ref().is_some_and(|t| t != source);
            let filter_op = exact_cgact_filter_op(
                &action,
                set.as_ref().and_then(EngineValue::as_int),
                set2.as_ref().and_then(EngineValue::as_int),
                source_flag7e,
            );
            if (has_region_args || cross_target)
                && let Some(fop) = filter_op
            {
                let src_dims = self.layer_surface_size(source);
                let def_x2 = src_dims.map_or(i64::MAX, |s| i64::from(s.width) - 1) as f64;
                let def_y2 = src_dims.map_or(i64::MAX, |s| i64::from(s.height) - 1) as f64;
                let region = if [x, y, x2, y2].iter().all(Option::is_none) {
                    None
                } else {
                    let rx = x.unwrap_or(0.0).round() as i64;
                    let ry = y.unwrap_or(0.0).round() as i64;
                    let rx2 = x2.unwrap_or(def_x2).round() as i64;
                    let ry2 = y2.unwrap_or(def_y2).round() as i64;
                    Some((rx, ry, rx2, ry2))
                };
                let dst = target.clone().unwrap_or_else(|| source.clone());
                let dst_flag = match &fop {
                    CgactFilterOp::RectPaint3(_) | CgactFilterOp::RectPaint2(_) => {
                        paint_flag(&action, set.as_ref(), region_whole)
                    }
                    _ if &dst != source => Some(source_flag7e),
                    _ => None,
                };
                if self.update_surface(&dst, dst_flag, SurfaceEdit::Filter(source, region, fop)) {
                    self.text.glyph_chains.remove(&dst);
                    self.tree.next_texture_seq();
                    return;
                }
            }

            if let Some(paint) = set
                .as_ref()
                .filter(|_| target.as_ref() == Some(source))
                .and_then(EngineValue::as_int)
                .and_then(|value| crate::surface::Paint::new(&action, value))
            {
                let region = match (x, y, x2, y2) {
                    (None, None, None, None) => None,
                    _ => Some((
                        x.unwrap_or(0.0).round() as i64,
                        y.unwrap_or(0.0).round() as i64,
                        x2.unwrap_or(i64::MAX as f64).round() as i64,
                        y2.unwrap_or(i64::MAX as f64).round() as i64,
                    )),
                };
                if self.update_surface(
                    source,
                    paint_flag(&action, set.as_ref(), region_whole),
                    SurfaceEdit::Repaint(paint, region),
                ) {
                    return;
                }
            }
            if let Some(fop) = filter_op {
                let src_dims = self.layer_surface_size(source);
                let def_x2 = src_dims.map_or(i64::MAX, |s| i64::from(s.width) - 1) as f64;
                let def_y2 = src_dims.map_or(i64::MAX, |s| i64::from(s.height) - 1) as f64;
                let region = if [x, y, x2, y2].iter().all(Option::is_none) {
                    None
                } else {
                    let rx = x.unwrap_or(0.0).round() as i64;
                    let ry = y.unwrap_or(0.0).round() as i64;
                    let rx2 = x2.unwrap_or(def_x2).round() as i64;
                    let ry2 = y2.unwrap_or(def_y2).round() as i64;
                    Some((rx, ry, rx2, ry2))
                };
                if self.update_surface(source, None, SurfaceEdit::Filter(source, region, fop)) {
                    self.text.glyph_chains.remove(source);
                    self.tree.next_texture_seq();
                    return;
                }
            }
        }

        if !executable {
            let reason = match status {
                OpStatus::Unimplemented(reason) => reason,
                OpStatus::Executable => unreachable!(),
            };
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::IMAGEOP_UNSUPPORTED,
                    format!(
                        "image op `{name}` not executed: {reason}; the layer keeps its existing pixels for drawing"
                    ),
                ),
            );
            return;
        }
        if self.layer_surface(source).is_none() {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::TEXTURE_MISSING,
                    format!(
                        "image op `{name}` on `{}` waits for its source pixels and retries when the asset arrives",
                        source.display()
                    ),
                ),
            );
            self.defer_image(&input);
            return;
        }
        self.push_diag(
            "CGACT",
            error::unimplemented(
                error::code::IMAGEOP_UNSUPPORTED,
                format!("image op `{name}` has no command-time kernel; the layer keeps its existing pixels"),
            ),
        );
    }
}

pub(crate) fn exact_cgact_filter_op(
    action: &ImageAction,
    set: Option<i64>,
    set2: Option<i64>,
    source_alpha_aware: bool,
) -> Option<CgactFilterOp> {
    use crate::surface::cgact_filter::CgactBlurKind;

    let s = set.unwrap_or(0);
    let s2 = set2.unwrap_or(0);
    Some(match action {
        ImageAction::Other("saido") => CgactFilterOp::Saido(s),
        ImageAction::Other("meido") => CgactFilterOp::Meido(s),
        ImageAction::Other("sepia") => CgactFilterOp::Sepia,
        ImageAction::Other("akarusa") => CgactFilterOp::Akarusa(s),
        ImageAction::Other("mono") => CgactFilterOp::Mono(s),
        ImageAction::Other("mosaic") => CgactFilterOp::Mosaic(s),
        ImageAction::Horizontal => CgactFilterOp::Horizontal,
        ImageAction::Vertical => CgactFilterOp::Vertical,
        ImageAction::Reverse => CgactFilterOp::Reverse,
        ImageAction::Other("raster") => CgactFilterOp::Raster {
            sin_amp: s,
            cos_amp: 0,
            phase: s2,
        },
        ImageAction::Other("raster2") => CgactFilterOp::Raster {
            sin_amp: 0,
            cos_amp: s,
            phase: s2,
        },
        ImageAction::Other("raster3") => CgactFilterOp::Raster {
            sin_amp: s,
            cos_amp: s,
            phase: s2,
        },
        ImageAction::RectPaint => CgactFilterOp::RectPaint(s),
        ImageAction::RectPaint2 => CgactFilterOp::RectPaint2(s),
        ImageAction::RectPaint3 => CgactFilterOp::RectPaint3(s),
        ImageAction::Trim => CgactFilterOp::Trim(s),
        ImageAction::Other("blur") => CgactFilterOp::Blur {
            kind: CgactBlurKind::Box,
            set: s,
            alpha_aware: source_alpha_aware,
        },
        ImageAction::Other("blur2") => CgactFilterOp::Blur {
            kind: CgactBlurKind::HorizontalSliding,
            set: s,
            alpha_aware: source_alpha_aware,
        },
        ImageAction::Other("blur3") => CgactFilterOp::Blur {
            kind: CgactBlurKind::VerticalSliding,
            set: s,
            alpha_aware: source_alpha_aware,
        },
        ImageAction::Other("blur4") => CgactFilterOp::Blur {
            kind: CgactBlurKind::MultiScale,
            set: s,
            alpha_aware: source_alpha_aware,
        },
        _ => return None,
    })
}
