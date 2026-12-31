mod prepare;
mod record;
mod rotation;
mod status;

use crate::layer::EngineValue;
use crate::layer::SizeU32;
use crate::layer::TextureRef;
use crate::op::ImageAction;
use crate::op::ImageOp;
use crate::op::ImageOpInput;
use crate::op::ImageOpLogMeta;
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
        if self.prepare_cgact_image_target(&input).is_none() {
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
        let (mut x, mut y, mut x2, mut y2) = (input.x, input.y, input.x2, input.y2);
        let whole_size = target
            .as_ref()
            .and_then(|t| self.nodes.get(t))
            .and_then(|n| n.layer.image_size())
            .or_else(|| self.nodes.get(source).and_then(|n| n.layer.image_size()));
        let region_whole = region_covers_whole(whole_size, x, y, x2, y2);
        let explicit_target = target.is_some();
        let target = target.or_else(|| Some(source.clone()));
        let Some(()) = self.try_fast_rotation(&input, &target) else {
            return;
        };

        let target_base = target.as_ref().and_then(|target| self.image_target_base(target));
        let Some(status) = self.compute_image_op_status(&input, &target, explicit_target) else {
            return;
        };

        let executable = status == OpStatus::Executable;
        let color_only = action.is_color_filter();

        let keeps_text_on_composite = matches!(
            &action,
            ImageAction::Merge
                | ImageAction::Merge2
                | ImageAction::Other("xor")
                | ImageAction::Other("and")
                | ImageAction::Other("mask_alpha")
        );
        let seq = self.next_texture_seq();
        let image_action = action.clone();
        let flag_effect = paint_flag(&image_action, set.as_ref(), region_whole)
            .or_else(|| action.is_layer_composite().then_some(true));

        let source_texture = self
            .nodes
            .get(source)
            .map(|n| n.layer.texture.clone())
            .filter(|t| !matches!(t, TextureRef::None));

        let alpha_aware = self
            .nodes
            .get(source)
            .is_some_and(|node| self.layer_pixel_alpha(&node.layer));

        let source_layer_alpha = self.nodes.get(source).map_or(256, |n| n.layer.alpha);

        let target_layer_alpha = target
            .as_ref()
            .or(Some(source))
            .and_then(|id| self.nodes.get(id))
            .map_or(256, |n| n.layer.alpha);

        let scaled_size = sx
            .zip(sy)
            .filter(|_| executable && image_action.is_scale())
            .map(|(w, h)| SizeU32 {
                width: w.round() as u32,
                height: h.round() as u32,
            });
        let scale_source_alpha = if image_action.is_scale() && target.as_ref() != Some(source) {
            Some(alpha_aware)
        } else {
            None
        };
        let source_flag7e = self
            .nodes
            .get(source)
            .is_some_and(|node| self.layer_pixel_alpha(&node.layer));
        if executable {
            if matches!(image_action, ImageAction::Merge | ImageAction::Merge2)
                && [sx, sy, x2, y2].iter().all(Option::is_none)
                && set.is_none()
                && set2.is_none()
                && set_str.is_none()
                && let (Some(dest), Some(upper)) = (target.as_ref(), self.layer_surface(source))
            {
                let blend = crate::surface::merge::Blend {
                    second: image_action == ImageAction::Merge2,
                    offset: (
                        x.unwrap_or_default().round() as i64,
                        y.unwrap_or_default().round() as i64,
                    ),
                    src_alpha: source_layer_alpha.clamp(0, 256) as u32,
                    dst_alpha: target_layer_alpha.clamp(0, 256) as u32,
                };
                if self.update_surface(dest, Some(true), SurfaceEdit::Merge(source, &upper, blend)) {
                    self.glyph_chains.remove(dest);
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
                    let skipped = match image_action {
                        ImageAction::SizeBox => source.width / size.width == 0,
                        ImageAction::SizeSupersample => size.width > source.width || size.height > source.height,
                        _ => false,
                    };
                    if skipped {
                        self.next_texture_seq();
                        return;
                    }
                }

                let hundredths = (region.is_none() && region_from_fixed)
                    .then_some([x, y, x2, y2])
                    .filter(|coords| coords.iter().all(Option::is_some))
                    .map(|coords| coords.map(|v| (v.unwrap_or_default() * 100.0).round() as i64))
                    .filter(|[left, top, right, bottom]| left <= right && top <= bottom);
                let edit = match image_action {
                    ImageAction::SizeBox => SurfaceEdit::Size4(source, size, region, false),
                    ImageAction::SizeSupersample => SurfaceEdit::Size4(source, size, region, true),
                    _ => {
                        if let Some(hundredths) = hundredths {
                            SurfaceEdit::ScaleHundredths(source, size, hundredths)
                        } else {
                            SurfaceEdit::Scale(source, size, image_action.is_bilinear_scale(), region)
                        }
                    }
                };
                if matches!(
                    image_action,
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
                    self.set_scaled_size(dest, size);
                    return;
                }
            }
            let has_region_args = [x, y, x2, y2].iter().any(Option::is_some);
            let cross_target = target.as_ref().is_some_and(|t| t != source);
            let filter_op = exact_cgact_filter_op(
                &image_action,
                set.as_ref().and_then(EngineValue::as_int),
                set2.as_ref().and_then(EngineValue::as_int),
                source_flag7e,
            );
            let sink_filter = filter_op.as_ref().is_some_and(|fop| {
                self.surface_sink_supports(&crate::surface::command::SurfaceOp::Filter {
                    region: if has_region_args { Some((0, 0, 0, 0)) } else { None },
                    op: *fop,
                })
            });
            let use_exact_bake = cross_target
                || image_action == ImageAction::Trim
                || sink_filter
                || (has_region_args && !matches!(image_action, ImageAction::Resize | ImageAction::Rotation));
            if use_exact_bake && let Some(fop) = filter_op {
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
                        paint_flag(&image_action, set.as_ref(), region_whole)
                    }
                    _ if &dst != source => Some(source_flag7e),
                    _ => None,
                };
                if self.update_surface(&dst, dst_flag, SurfaceEdit::Filter(source, region, fop)) {
                    self.glyph_chains.remove(&dst);
                    self.next_texture_seq();
                    return;
                }
            }

            if let Some(paint) = set
                .as_ref()
                .filter(|_| target.as_ref() == Some(source))
                .and_then(EngineValue::as_int)
                .and_then(|value| crate::surface::Paint::new(&image_action, value))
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
                    paint_flag(&image_action, set.as_ref(), region_whole),
                    SurfaceEdit::Repaint(paint, region),
                ) {
                    return;
                }
            }
        }

        let resize_base = if executable && image_action.is_resize() {
            self.nodes.get(source).and_then(|n| {
                let w = self.query_layer_size(&n.layer, true).ok()?;
                let h = self.query_layer_size(&n.layer, false).ok()?;
                (w > 0 && h > 0).then_some((w as u32, h as u32))
            })
        } else {
            None
        };
        if executable
            && image_action.is_resize()
            && let Some((base_w, base_h)) = resize_base
        {
            x = x.or(Some(0.0));
            y = y.or(Some(0.0));
            x2 = x2.or_else(|| Some(f64::from(base_w - 1)));
            y2 = y2.or_else(|| Some(f64::from(base_h - 1)));
            let (dx, dy, dx2, dy2) = (
                x.map_or(0.0, |v| v.round()) as i64,
                y.map_or(0.0, |v| v.round()) as i64,
                x2.map_or(0.0, |v| v.round()) as i64,
                y2.map_or(0.0, |v| v.round()) as i64,
            );
            let new_w = i64::from(base_w) + dx + dx2;
            let new_h = i64::from(base_h) + dy + dy2;
            let dest = target.clone().unwrap_or_else(|| source.clone());
            if new_w >= 1 && new_h >= 1 && new_w <= 0x2000 && new_h <= 0x2000 {
                let flag = Some(source_flag7e || dx > 0 || dy > 0 || dx2 > 0 || dy2 > 0);
                if !self.nodes.contains_key(&dest) && !self.create_cgact_target(&dest, TextureRef::SolidBlack1x1, None)
                {
                    return;
                }
                if self.update_surface(&dest, flag, SurfaceEdit::Resize(source, dx, dy, dx2, dy2)) {
                    self.resize_layer_record(&dest, new_w, new_h);
                    self.next_texture_seq();
                    return;
                }
                self.resize_layer_record(&dest, new_w, new_h);
            }
        }
        let op = ImageOp {
            seq,
            source: source.clone(),
            source2: None,
            source3: None,
            target: target.clone(),
            source_texture,
            target_base,
            texts: Vec::new(),
            texts_signature: 0,
            action,
            set,
            set2,
            set_str,
            sx,
            sy,
            x,
            y,
            x2,
            y2,
            region_from_fixed,
            alpha_aware,
            source_alpha: source_layer_alpha,
            target_alpha: target_layer_alpha,
            resize_base,
            status,
        };
        let log_meta = ImageOpLogMeta {
            explicit_target,
            executable,
            flag_effect,
            scaled_size,
            scale_source_alpha,
        };
        self.record_cgact_image_log(&op, &log_meta);

        self.finish_cgact_image(name, executable, color_only, keeps_text_on_composite, target, status);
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
