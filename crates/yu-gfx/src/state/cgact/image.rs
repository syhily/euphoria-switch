mod prepare;
mod record;
mod rotation;
mod status;

use std::sync::Arc;

use crate::error;
use crate::layer::EngineValue;
use crate::layer::LayerId;
use crate::layer::LayerStatus;
use crate::layer::SizeU32;
use crate::layer::TextureRef;
use crate::op::ImageAction;
use crate::op::ImageOp;
use crate::op::OpStatus;
use crate::state::GfxState;
use crate::state::cg::SurfaceEdit;
use crate::state::cg::rect_paint_precheck;
use crate::state::paint_flag;
use crate::state::region_covers_whole;
impl GfxState {
    #[allow(clippy::too_many_arguments)]
    pub fn cgact_image(
        &mut self,
        name: &str,
        action: ImageAction,
        source: &LayerId,
        target: Option<LayerId>,
        set: Option<EngineValue>,
        set2: Option<EngineValue>,
        set_str: Option<Vec<u8>>,
        sx: Option<f64>,
        sy: Option<f64>,
        mut x: Option<f64>,
        mut y: Option<f64>,
        mut x2: Option<f64>,
        mut y2: Option<f64>,
        region_from_fixed: bool,
    ) {
        let Some(()) =
            self.prepare_cgact_image_target(&action, source, &target, &set, &set2, &set_str, sx, sy, x, y, x2, y2)
        else {
            return;
        };
        let region_whole = region_covers_whole(self.nodes.get(source).and_then(|n| n.layer.image_size()), x, y, x2, y2);
        let explicit_target = target.is_some();
        let target = target.or_else(|| Some(source.clone()));
        let Some(()) = self.try_fast_rotation(&action, &set, &set2, &set_str, source, sx, sy, &target, x, x2, y, y2)
        else {
            return ();
        };

        let target_base = target.as_ref().and_then(|target| self.image_target_base(target));
        let Some(status) = self.compute_image_op_status(
            &action,
            source,
            &target,
            explicit_target,
            &set,
            &set2,
            &set_str,
            sx,
            sy,
            x,
            y,
            x2,
            y2,
        ) else {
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
        let flag_effect = paint_flag(&image_action, set.as_ref(), region_whole);

        let source_texture = self
            .nodes
            .get(source)
            .map(|n| n.layer.texture.clone())
            .filter(|t| !matches!(t, TextureRef::None));

        let alpha_aware = self.nodes.get(source).is_some_and(|n| n.layer.alpha_aware);

        let source_layer_alpha = self.nodes.get(source).map(|n| n.layer.alpha).unwrap_or(256);

        let target_layer_alpha = target
            .as_ref()
            .or(Some(source))
            .and_then(|id| self.nodes.get(id))
            .map(|n| n.layer.alpha)
            .unwrap_or(256);

        let scaled_size = sx
            .zip(sy)
            .filter(|_| executable && image_action.is_scale())
            .map(|(w, h)| SizeU32 {
                width: w.round() as u32,
                height: h.round() as u32,
            });
        let scale_source_alpha = image_action.is_scale()
            && self
                .nodes
                .get(source)
                .is_some_and(|node| self.layer_pixel_alpha(&node.layer));
        if executable {
            if matches!(image_action, ImageAction::Merge | ImageAction::Merge2)
                && [sx, sy, x2, y2].iter().all(Option::is_none)
                && set.is_none()
                && set2.is_none()
                && set_str.is_none()
            {
                if let (Some(dest), Some(upper)) = (target.as_ref(), self.layer_surface(source)) {
                    let blend = crate::surface::merge::Blend {
                        second: image_action == ImageAction::Merge2,
                        offset: (
                            x.unwrap_or_default().round() as i64,
                            y.unwrap_or_default().round() as i64,
                        ),
                        src_alpha: source_layer_alpha.clamp(0, 256) as u32,
                        dst_alpha: target_layer_alpha.clamp(0, 256) as u32,
                    };
                    if self.update_surface(dest, None, SurfaceEdit::Merge(&upper, blend)) {
                        self.glyph_chains.remove(dest);
                        return;
                    }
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
                        ImageAction::Other("size4") => source.width / size.width == 0,
                        ImageAction::Other("size4ss") => size.width > source.width || size.height > source.height,
                        _ => false,
                    };
                    if skipped {
                        self.next_texture_seq();
                        return;
                    }
                }

                let hundredths = (region.is_none() && region_from_fixed)
                    .then(|| [x, y, x2, y2])
                    .filter(|coords| coords.iter().all(Option::is_some))
                    .map(|coords| coords.map(|v| (v.unwrap_or_default() * 100.0).round() as i64))
                    .filter(|[left, top, right, bottom]| left <= right && top <= bottom);
                let edit = match image_action {
                    ImageAction::Other("size4") => SurfaceEdit::Size4(source, size, region, false),
                    ImageAction::Other("size4ss") => SurfaceEdit::Size4(source, size, region, true),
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
                    ImageAction::SizeNearest | ImageAction::SizeBilinear | ImageAction::Other("size4" | "size4ss")
                ) && (region.is_some() || hundredths.is_some() || [x, y, x2, y2].iter().all(Option::is_none))
                    && (1..=8192).contains(&size.width)
                    && (1..=8192).contains(&size.height)
                    && size.width * size.height <= 128 * 1024 * 1024 / 4
                    && self.update_surface(dest, None, edit)
                {
                    if let Some(node) = self.nodes.get_mut(dest) {
                        Arc::make_mut(&mut node.layer).alpha_aware = scale_source_alpha;
                    }
                    self.set_scaled_size(dest, size);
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
        if executable && image_action.is_resize() {
            if let Some((base_w, base_h)) = resize_base {
                x = x.or(Some(0.0));
                y = y.or(Some(0.0));
                x2 = x2.or(Some(f64::from(base_w - 1)));
                y2 = y2.or(Some(f64::from(base_h - 1)));
                let (dx, dy, dx2, dy2) = (
                    x.map_or(0.0, |v| v.round()) as i64,
                    y.map_or(0.0, |v| v.round()) as i64,
                    x2.map_or(0.0, |v| v.round()) as i64,
                    y2.map_or(0.0, |v| v.round()) as i64,
                );
                let new_w = i64::from(base_w) + dx + dx2;
                let new_h = i64::from(base_h) + dy + dy2;
                let dest = target.clone().unwrap_or_else(|| source.clone());
                if new_w >= 1 && new_h >= 1 && new_w <= 0x2000 {
                    let flag = (dx > 0 || dy > 0 || dx2 > 0 || dy2 > 0).then_some(true);
                    if !self.nodes.contains_key(&dest)
                        && !self.create_cgact_target(&dest, TextureRef::SolidBlack1x1, None)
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
        }
        self.record_cgact_image_log(
            seq,
            source,
            &target,
            source_texture,
            target_base,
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
            source_layer_alpha,
            target_layer_alpha,
            resize_base,
            status,
            flag_effect,
            scaled_size,
            scale_source_alpha,
            explicit_target,
            executable,
            &image_action,
        );

        self.finish_cgact_image(name, executable, color_only, keeps_text_on_composite, target, status);
    }
}
