use std::rc::Rc;

use crate::layer::EngineValue;
use crate::op::ImageAction;
use crate::state::GfxState;
use crate::state::cg::SurfaceEdit;
use crate::state::cgact::image::CgactFilterOp;
use crate::state::cgact::image::ImageOpPlan;
use crate::state::cgact::image::exact_cgact_filter_op;
use crate::state::paint_flag;

impl GfxState {
    pub(super) fn apply_cgact_image(&mut self, op: &ImageOpPlan<'_>) -> Option<()> {
        self.cgact_image_merge(op)?;
        self.cgact_image_scale(op)?;
        self.cgact_image_resize(op)?;
        let filter_op = exact_cgact_filter_op(
            &op.action,
            op.set.as_ref().and_then(EngineValue::as_int),
            op.set2.as_ref().and_then(EngineValue::as_int),
            op.source_flag7e,
        );
        self.cgact_image_region_filter(op, filter_op)?;
        self.cgact_image_repaint(op)?;
        self.cgact_image_source_filter(op, filter_op)
    }

    fn cgact_image_merge(&mut self, op: &ImageOpPlan<'_>) -> Option<()> {
        let plain =
            [op.sx, op.sy].iter().all(Option::is_none) && op.set.is_none() && op.set2.is_none() && op.set_str.is_none();
        if !plain || !matches!(&op.action, ImageAction::Merge | ImageAction::Merge2) {
            return Some(());
        }
        let (Some(dest), Some(upper)) = (op.target.as_ref(), self.layer_surface(&op.source)) else {
            return Some(());
        };
        let blend = crate::surface::merge::Blend {
            second: op.action == ImageAction::Merge2,
            offset: (
                op.x.unwrap_or_default().round() as i64,
                op.y.unwrap_or_default().round() as i64,
            ),
            src_alpha: op.source_layer_alpha.clamp(0, 256) as u32,
            dst_alpha: op.target_layer_alpha.clamp(0, 256) as u32,
        };
        if self.update_surface(dest, Some(true), SurfaceEdit::Merge(&op.source, &upper, blend)) {
            self.text.glyph_chains.remove(dest);
            return None;
        }
        Some(())
    }

    fn cgact_image_scale(&mut self, op: &ImageOpPlan<'_>) -> Option<()> {
        let (Some(size), Some(dest)) = (op.scaled_size, op.target.as_ref()) else {
            return Some(());
        };
        let region = fixed_region(op.x, op.y, op.x2, op.y2);
        if let Some(source) = self.layer_surface_size(&op.source) {
            let skipped = match &op.action {
                ImageAction::SizeBox => source.width / size.width == 0,
                ImageAction::SizeSupersample => size.width > source.width || size.height > source.height,
                _ => false,
            };
            if skipped {
                self.tree.next_texture_seq();
                return None;
            }
        }
        let hundredths = (region.is_none() && op.region_from_fixed)
            .then_some([op.x, op.y, op.x2, op.y2])
            .filter(|coords| coords.iter().all(Option::is_some))
            .map(|coords| coords.map(|v| (v.unwrap_or_default() * 100.0).round() as i64))
            .filter(|[left, top, right, bottom]| left <= right && top <= bottom);
        let edit = match (&op.action, hundredths) {
            (ImageAction::SizeBox, _) => SurfaceEdit::Size4(&op.source, size, region, false),
            (ImageAction::SizeSupersample, _) => SurfaceEdit::Size4(&op.source, size, region, true),
            (_, Some(hundredths)) => SurfaceEdit::ScaleHundredths(&op.source, size, hundredths),
            _ => SurfaceEdit::Scale(&op.source, size, op.action.is_bilinear_scale(), region),
        };
        let size_action = matches!(
            &op.action,
            ImageAction::SizeNearest | ImageAction::SizeBilinear | ImageAction::SizeBox | ImageAction::SizeSupersample
        );
        let unbounded = [op.x, op.y, op.x2, op.y2].iter().all(Option::is_none);
        let sane = (1..=8192).contains(&size.width)
            && (1..=8192).contains(&size.height)
            && size.width * size.height <= 128 * 1024 * 1024 / 4;
        if !(size_action && (region.is_some() || hundredths.is_some() || unbounded) && sane) {
            return Some(());
        }
        if self.update_surface(dest, op.scale_source_alpha, edit) {
            self.tree.set_scaled_size(dest, size);
            return None;
        }
        Some(())
    }

    fn cgact_image_resize(&mut self, op: &ImageOpPlan<'_>) -> Option<()> {
        if op.action != ImageAction::Resize {
            return Some(());
        }
        let Some(dest) = op.target.as_ref() else {
            return Some(());
        };
        let full = self
            .layer_surface(&op.source)
            .map_or((0, 0), |s| (i64::from(s.canvas().width), i64::from(s.canvas().height)));
        let rx = op.x.unwrap_or(0.0).round() as i64;
        let ry = op.y.unwrap_or(0.0).round() as i64;
        let rx2 = op.x2.map_or(full.0 - 1, |v| v.round() as i64);
        let ry2 = op.y2.map_or(full.1 - 1, |v| v.round() as i64);
        if self.update_surface(dest, None, SurfaceEdit::Resize(&op.source, rx, ry, rx2, ry2)) {
            if let Some(size) = self.layer_surface(dest).map(|surface| surface.canvas()) {
                self.tree.set_scaled_size(dest, size);
            }
            if let Some(node) = self.tree.nodes.get_mut(dest) {
                Rc::make_mut(&mut node.layer).alpha_aware = true;
            }
            self.text.glyph_chains.remove(dest);
            self.tree.next_texture_seq();
            return None;
        }
        Some(())
    }

    fn cgact_image_region_filter(&mut self, op: &ImageOpPlan<'_>, filter_op: Option<CgactFilterOp>) -> Option<()> {
        let has_region_args = [op.x, op.y, op.x2, op.y2].iter().any(Option::is_some);
        let cross_target = op.target.as_ref().is_some_and(|t| t != &op.source);
        let Some(fop) = filter_op.filter(|_| has_region_args || cross_target) else {
            return Some(());
        };
        let region = self.filter_region(op);
        let dst = op.target.clone().unwrap_or_else(|| op.source.clone());
        let dst_flag = match &fop {
            CgactFilterOp::RectPaint3(_) | CgactFilterOp::RectPaint2(_) => {
                paint_flag(&op.action, op.set.as_ref(), op.region_whole)
            }
            _ if dst != op.source => Some(op.source_flag7e),
            _ => None,
        };
        if self.update_surface(&dst, dst_flag, SurfaceEdit::Filter(&op.source, region, fop)) {
            self.text.glyph_chains.remove(&dst);
            self.tree.next_texture_seq();
            return None;
        }
        Some(())
    }

    fn cgact_image_repaint(&mut self, op: &ImageOpPlan<'_>) -> Option<()> {
        let paint = op
            .set
            .as_ref()
            .filter(|_| op.target.as_ref() == Some(&op.source))
            .and_then(EngineValue::as_int)
            .and_then(|value| crate::surface::Paint::new(&op.action, value));
        let Some(paint) = paint else {
            return Some(());
        };
        let region = match (op.x, op.y, op.x2, op.y2) {
            (None, None, None, None) => None,
            _ => Some((
                op.x.unwrap_or(0.0).round() as i64,
                op.y.unwrap_or(0.0).round() as i64,
                op.x2.unwrap_or(i64::MAX as f64).round() as i64,
                op.y2.unwrap_or(i64::MAX as f64).round() as i64,
            )),
        };
        let flag = paint_flag(&op.action, op.set.as_ref(), op.region_whole);
        if self.update_surface(&op.source, flag, SurfaceEdit::Repaint(paint, region)) {
            return None;
        }
        Some(())
    }

    fn cgact_image_source_filter(&mut self, op: &ImageOpPlan<'_>, filter_op: Option<CgactFilterOp>) -> Option<()> {
        let Some(fop) = filter_op else {
            return Some(());
        };
        let region = self.filter_region(op);
        if self.update_surface(&op.source, None, SurfaceEdit::Filter(&op.source, region, fop)) {
            self.text.glyph_chains.remove(&op.source);
            self.tree.next_texture_seq();
            return None;
        }
        Some(())
    }

    fn filter_region(&self, op: &ImageOpPlan<'_>) -> Option<(i64, i64, i64, i64)> {
        if [op.x, op.y, op.x2, op.y2].iter().all(Option::is_none) {
            return None;
        }
        let src_dims = self.layer_surface_size(&op.source);
        let def_x2 = src_dims.map_or(i64::MAX, |s| i64::from(s.width) - 1) as f64;
        let def_y2 = src_dims.map_or(i64::MAX, |s| i64::from(s.height) - 1) as f64;
        Some((
            op.x.unwrap_or(0.0).round() as i64,
            op.y.unwrap_or(0.0).round() as i64,
            op.x2.unwrap_or(def_x2).round() as i64,
            op.y2.unwrap_or(def_y2).round() as i64,
        ))
    }
}

fn fixed_region(x: Option<f64>, y: Option<f64>, x2: Option<f64>, y2: Option<f64>) -> Option<[i32; 4]> {
    match (x, y, x2, y2) {
        (Some(x), Some(y), Some(x2), Some(y2)) if x <= x2 && y <= y2 => {
            let coords = [x, y, x2, y2];
            coords
                .iter()
                .all(|&v| f64::from(v as i32) == v)
                .then(|| coords.map(|v| v as i32))
        }
        _ => None,
    }
}
