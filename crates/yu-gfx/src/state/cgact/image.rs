mod apply;
mod prepare;
mod status;

use crate::error;
use crate::layer::EngineValue;
use crate::layer::LayerId;
use crate::layer::SizeU32;
use crate::op::ImageAction;
use crate::op::ImageOpInput;
use crate::op::OpStatus;
use crate::state::GfxState;
use crate::state::region_covers_whole;
use crate::surface::cgact_filter::CgactFilterOp;

pub(super) struct ImageOpPlan<'a> {
    action: ImageAction,
    source: LayerId,
    target: Option<LayerId>,
    set: Option<EngineValue>,
    set2: Option<EngineValue>,
    set_str: Option<Vec<u8>>,
    name: &'a str,
    sx: Option<f64>,
    sy: Option<f64>,
    x: Option<f64>,
    y: Option<f64>,
    x2: Option<f64>,
    y2: Option<f64>,
    region_from_fixed: bool,
    region_whole: bool,
    source_layer_alpha: i16,
    target_layer_alpha: i16,
    scaled_size: Option<SizeU32>,
    scale_source_alpha: Option<bool>,
    source_flag7e: bool,
    status: OpStatus,
}

impl ImageOpPlan<'_> {
    fn executable(&self) -> bool {
        self.status == OpStatus::Executable
    }
}

impl GfxState {
    pub fn cgact_image(&mut self, input: ImageOpInput<'_>) {
        if self.reject_cgact_frontend_args(&input) {
            return;
        }
        self.retry_deferred_ops();
        if self.prepare_cgact_image_target(&input).is_none() {
            return;
        }
        if self.image_op_waits_for_deferred(&input) {
            self.defer_image(&input);
            return;
        }
        let explicit_target = input.target.is_some();
        let whole_size = input
            .target
            .as_ref()
            .and_then(|t| self.tree.nodes.get(t))
            .and_then(|n| n.layer.image_size())
            .or_else(|| self.tree.nodes.get(&input.source).and_then(|n| n.layer.image_size()));
        let region_whole = region_covers_whole(whole_size, input.x, input.y, input.x2, input.y2);
        let target = input.target.clone().or_else(|| Some(input.source.clone()));
        let Some(()) = self.try_fast_rotation(&input, &target) else {
            return;
        };
        let Some(status) = self.compute_image_op_status(&input, &target, explicit_target) else {
            return;
        };
        self.tree.next_texture_seq();
        let op = self.image_op_plan(&input, target, status, region_whole);
        if op.executable() && self.apply_cgact_image(&op).is_none() {
            return;
        }
        if !op.executable() {
            let OpStatus::Unimplemented(reason) = op.status else {
                unreachable!("an executable plan keeps running")
            };
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::IMAGEOP_UNSUPPORTED,
                    format!(
                        "image op `{}` not executed: {reason}; the layer keeps its existing pixels for drawing",
                        op.name
                    ),
                ),
            );
            return;
        }
        if self.layer_surface(&op.source).is_none() {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::TEXTURE_MISSING,
                    format!(
                        "image op `{}` on `{}` waits for its source pixels and retries when the asset arrives",
                        op.name,
                        op.source.display()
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
                format!(
                    "image op `{}` has no command-time kernel; the layer keeps its existing pixels",
                    op.name
                ),
            ),
        );
    }

    fn image_op_waits_for_deferred(&mut self, input: &ImageOpInput<'_>) -> bool {
        let waits = self.surfaces.has_deferred_ops(&input.source)
            || input
                .target
                .as_ref()
                .is_some_and(|dest| !self.tree.nodes.contains_key(dest) || self.surfaces.has_deferred_ops(dest));
        if waits
            && let Some(dest) = input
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
        waits
    }

    fn image_op_plan<'a>(
        &self,
        input: &ImageOpInput<'a>,
        target: Option<LayerId>,
        status: OpStatus,
        region_whole: bool,
    ) -> ImageOpPlan<'a> {
        let source = &input.source;
        let executable = status == OpStatus::Executable;
        let alpha_aware = self
            .tree
            .nodes
            .get(source)
            .is_some_and(|node| self.layer_pixel_alpha(&node.layer));
        let scaled_size = input
            .sx
            .zip(input.sy)
            .filter(|_| executable && input.action.is_scale())
            .map(|(w, h)| SizeU32 {
                width: w.round() as u32,
                height: h.round() as u32,
            });
        ImageOpPlan {
            action: input.action.clone(),
            source: input.source.clone(),
            target: target.clone(),
            set: input.set.clone(),
            set2: input.set2.clone(),
            set_str: input.set_str.clone(),
            name: input.name,
            sx: input.sx,
            sy: input.sy,
            x: input.x,
            y: input.y,
            x2: input.x2,
            y2: input.y2,
            region_from_fixed: input.region_from_fixed,
            region_whole,
            source_layer_alpha: self.tree.nodes.get(source).map_or(256, |n| n.layer.alpha),
            target_layer_alpha: target
                .as_ref()
                .or(Some(source))
                .and_then(|id| self.tree.nodes.get(id))
                .map_or(256, |n| n.layer.alpha),
            scaled_size,
            scale_source_alpha: (input.action.is_scale() && target.as_ref() != Some(source)).then_some(alpha_aware),
            source_flag7e: alpha_aware,
            status,
        }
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
