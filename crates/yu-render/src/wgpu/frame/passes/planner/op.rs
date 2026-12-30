use yu_diag::Diag;
use yu_gfx::Op;
use yu_gfx::fixed_pipeline_alpha;

use crate::wgpu::frame::passes::DrawKind;
use crate::wgpu::frame::passes::PlannedPass;
use crate::wgpu::frame::passes::planner::Planner;
use crate::wgpu::frame::passes::planner::draw::ExactLayerStyle;
use crate::wgpu::frame::passes::planner::draw::UvDrawDesc;
use crate::wgpu::frame::passes::status_reason;
use crate::wgpu::pipelines::FilterKind;

impl Planner<'_> {
    pub(crate) fn plan_op(&mut self, op: &Op, out: &mut PlannedPass) -> Result<(), Diag> {
        if self.counted {
            self.acc.ops_total += 1;
        }

        self.plan_op_inner(op, out)
    }

    pub(crate) fn plan_op_inner(&mut self, op: &Op, out: &mut PlannedPass) -> Result<(), Diag> {
        match op {
            Op::Layer(layer) => self.plan_layer(op, layer, out),
            Op::Group(group) => {
                if !group.layer.visible {
                    self.skip(op, "invisible");
                    return Ok(());
                }
                if let Some(why) = status_reason(op) {
                    self.skip(op, why);
                    return Ok(());
                }
                let blend = group.layer.blend;
                let Some(target) = self.targets.offscreen(&group.offscreen) else {
                    self.skip(op, "offscreen.missing");
                    return Ok(());
                };
                let (width, height) = (target.width, target.height);
                if width == 0 || height == 0 {
                    self.skip(op, "group.size.zero");
                    return Ok(());
                }
                let view = target.view.clone();
                let (x, y) = (group.layer.transform.x, group.layer.transform.y);
                let (scale_x, scale_y) = group.layer.affine_scale();
                let alpha = fixed_pipeline_alpha(group.layer.alpha) as f32;
                let filter = FilterKind::from_mode(self.frame.filter.mag);
                self.draw_uv(
                    out,
                    blend,
                    target.id,
                    &view,
                    filter,
                    UvDrawDesc {
                        x,
                        y,
                        width: f64::from(width) * scale_x,
                        height: f64::from(height) * scale_y,
                        alpha,
                        kind: DrawKind::GroupQuad,
                        uv: [0.0, 0.0, 1.0, 1.0],
                        transition_mask: false,
                        exact_style: Some(ExactLayerStyle {
                            layer_a: group.layer.alpha,
                            pixel_alpha: group.layer.alpha_aware,
                            src_size: (width, height),
                        }),
                    },
                )
            }
            Op::Transition(transition) => self.plan_transition(op, transition, out),
            Op::Mask(_) => {
                let reason = status_reason(op).unwrap_or("mask.unsupported");
                self.skip(op, reason);
                Ok(())
            }
            Op::Copy(_) => {
                let reason = status_reason(op).unwrap_or("copy.unsupported");
                self.skip(op, reason);
                Ok(())
            }
            Op::Image(_) => {
                let reason = status_reason(op).unwrap_or("imageop.unsupported");
                self.skip(op, reason);
                Ok(())
            }
        }
    }
}
