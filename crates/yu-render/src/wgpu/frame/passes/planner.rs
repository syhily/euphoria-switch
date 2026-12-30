mod draw;
mod layer;
mod op;
mod source;

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::rc::Rc;

use yu_diag::Diag;
use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::Op;

use crate::core::TextureStore;
use crate::wgpu::device::GpuContext;
use crate::wgpu::frame::passes::Accum;
use crate::wgpu::frame::passes::DrawKind;
use crate::wgpu::frame::passes::PlannedPass;
use crate::wgpu::frame::passes::pick_filter;
use crate::wgpu::frame::passes::planner::draw::UvDrawDesc;
use crate::wgpu::frame::passes::status_reason;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;
use crate::wgpu::textures::Vertex;

pub(crate) struct Planner<'a> {
    pub(crate) ctx: &'a GpuContext,
    pub(crate) frame: &'a CompositorFrame,
    pub(crate) layers: &'a HashMap<&'a LayerId, &'a Layer>,
    pub(crate) textures: &'a mut TextureStore,
    pub(crate) gpu: &'a mut TextureCache,
    pub(crate) pipelines: &'a mut PipelineCache,
    pub(crate) targets: &'a mut TargetSet,
    pub(crate) vertices: &'a mut Vec<Vertex>,
    pub(crate) acc: &'a mut Accum,
    pub(crate) contents: &'a Contents,
    pub(crate) bases: &'a mut BTreeMap<(LayerId, u64), Rc<TexRef>>,
    pub(crate) views: &'a rustc_hash::FxHashMap<u64, wgpu::TextureView>,
    pub(crate) dst_width: u32,
    pub(crate) dst_height: u32,
    pub(crate) counted: bool,
    pub(crate) exact_compute: bool,
    pub(crate) raster_layers: bool,
}

impl Planner<'_> {
    pub(crate) fn skip(&mut self, op: &Op, reason: impl crate::core::report::IntoSkip) {
        if self.counted {
            self.acc.skip(op, reason);
        }
    }
    pub(super) fn drawn(&mut self) {
        if self.counted {
            self.acc.ops_drawn += 1;
        }
    }
    pub(super) fn plan_transition(
        &mut self,
        op: &Op,
        transition: &yu_gfx::TransitionDraw,
        out: &mut PlannedPass,
    ) -> Result<(), Diag> {
        let layer = &transition.layer;
        if !layer.visible {
            self.skip(op, "invisible");
            return Ok(());
        }
        if let Some(why) = status_reason(op) {
            self.skip(op, why);
            return Ok(());
        }
        let blend = layer.blend;

        let from = match self.transition_source(transition.from_layer.as_ref(), &transition.from) {
            Ok(value) => value,
            Err(reason) => {
                self.skip(op, reason);
                return Ok(());
            }
        };
        let mask = match &transition.to {
            Some(to) => {
                let resolved = match transition.to_base.as_ref() {
                    Some(base) => self.transition_source(None, base),
                    None => match transition.to_layer.as_ref() {
                        Some(id) => self.transition_source(Some(id), to),
                        None => self.transition_source(None, to),
                    },
                };
                match resolved {
                    Ok(value) => value,
                    Err(reason) => {
                        self.skip(op, reason);
                        return Ok(());
                    }
                }
            }
            None => {
                return self.plan_layer(op, layer, out);
            }
        };
        let (width, height) = match layer.image_size() {
            Some(size) => (size.width, size.height),
            None => (from.1, from.2),
        };
        let filter = pick_filter(self.frame, from.1, from.2, width, height);

        let sa = yu_gfx::fixed_pipeline_alpha(layer.alpha) as f32;

        let (draw_w, draw_h) = match self.contents.for_layer(&layer.id, &layer.texture) {
            Some(content) => match content.display {
                Some((w, h)) => (w, h),
                None => (f64::from(width), f64::from(height)),
            },
            None => (f64::from(width), f64::from(height)),
        };

        let (draw_uv, mask_uv) = (from.3, mask.3);
        let mask_flags = i32::from(transition.mask_transform.reverse)
            | (i32::from(transition.mask_transform.flip_h) << 1)
            | (i32::from(transition.mask_transform.flip_v) << 2);
        let (x, y) = (layer.transform.x, layer.transform.y);
        let (scale_x, scale_y) = layer.affine_scale();
        let draw_w = draw_w * scale_x;
        let draw_h = draw_h * scale_y;
        if draw_w != 0.0 && draw_h != 0.0 && layer.alpha > 0 {
            let (mask_w, mask_h) = (mask.1, mask.2);
            let _ = mask_uv;
            self.draw_uv(
                out,
                blend,
                from.0,
                &from.4,
                filter,
                UvDrawDesc {
                    x,
                    y,
                    width: draw_w,
                    height: draw_h,
                    alpha: sa,
                    kind: DrawKind::Quad,
                    uv: draw_uv,
                    transition_mask: true,
                    exact_style: Some(crate::wgpu::frame::passes::planner::draw::ExactLayerStyle {
                        layer_a: layer.alpha,
                        pixel_alpha: layer.alpha_aware,
                        src_size: (from.1, from.2),
                    }),
                },
            )?;
            if let Some(last) = out.draws.last_mut()
                && let Some(ex) = last.exact.as_mut()
            {
                ex.t = i32::from(transition.t);
                ex.ta = i32::from(transition.ta);
                ex.mask_tex_id = Some(mask.0);
                ex.mask_size = (mask_w, mask_h);
                ex.mask_flags = mask_flags as u32;
            }
        }
        Ok(())
    }
}
