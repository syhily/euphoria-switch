use std::rc::Rc;

use yu_diag::Diag;
use yu_gfx::BlendMode;

use crate::wgpu::exact_compose::ExactBatchItem;
use crate::wgpu::exact_compose::ExactGpuParams;
use crate::wgpu::frame::passes::PaintCmd;
use crate::wgpu::frame::passes::PlannedPass;
use crate::wgpu::frame::passes::PlannedTarget;
use crate::wgpu::frame::passes::QuadRectU32;
use crate::wgpu::frame::passes::push_quad;
use crate::wgpu::frame::prepare_frozen::FrozenPreparer;
use crate::wgpu::pipelines::RenderKey;
use crate::wgpu::surfaces::TexRef;

impl FrozenPreparer<'_, '_> {
    pub(super) fn build_gpu_composite(
        &mut self,
        spec: &yu_gfx::surface::composite::GpuCompositePlan,
    ) -> Result<Option<Rc<TexRef>>, Diag> {
        let width = spec.size.width;
        let height = spec.size.height;
        if width == 0 || height == 0 {
            return Ok(None);
        }
        for layer in &spec.layers {
            if layer.width == 0 || layer.height == 0 {
                continue;
            }
            if BlendMode::from_code(i64::from(layer.mode_code)).is_none() {
                return Ok(None);
            }
        }

        let out = self.surfaces.acquire(self.ctx, width, height, "frozen gpu composite")?;
        self.writes.remember(&out);

        let mut items: Vec<ExactBatchItem> = Vec::with_capacity(spec.layers.len());
        for layer in &spec.layers {
            if layer.width == 0 || layer.height == 0 {
                continue;
            }
            let Some((src_tex_ref, unit_solid)) = self.layer_source_tex(layer)? else {
                return Ok(None);
            };
            let left = layer.dst_x.min(width);
            let top = layer.dst_y.min(height);
            let right = layer.dst_x.saturating_add(layer.width).min(width);
            let bottom = layer.dst_y.saturating_add(layer.height).min(height);
            if right <= left || bottom <= top {
                continue;
            }
            let (src_w, src_h) = if unit_solid {
                (1, 1)
            } else {
                let (sw, sh) = (src_tex_ref.width, src_tex_ref.height);
                if sw != layer.width || sh != layer.height {
                    return Ok(None);
                }
                (sw, sh)
            };
            items.push(ExactBatchItem {
                params: ExactGpuParams {
                    dst_w: width,
                    dst_h: height,
                    src_tex_w: src_w,
                    src_tex_h: src_h,
                    mask_tex_w: 0,
                    mask_tex_h: 0,
                    clip_x0: left as i32,
                    clip_y0: top as i32,
                    clip_w: right - left,
                    clip_h: bottom - top,
                    layer_a: i32::from(layer.layer_a),
                    mode_code: u32::from(layer.mode_code),
                    flags: if layer.pixel_alpha { 513 } else { 512 },
                    t: 0,
                    ta: 0,
                    pad0: 0,
                    left: layer.dst_x as f32,
                    top: layer.dst_y as f32,
                    dest_w: layer.width as f32,
                    dest_h: layer.height as f32,
                    uv0: 0.0,
                    uv1: 0.0,
                    uv2: 1.0,
                    uv3: 1.0,
                },
                src_key: src_tex_ref.id,
                src_view: src_tex_ref.view.clone(),
                mask_key: 0,
                mask_view: None,
            });
        }

        if items.is_empty() {
            let mut pass = PlannedPass {
                target: Some(PlannedTarget::Commands),
                ..PlannedPass::default()
            };
            pass.clear_colors.push((
                out.id,
                [
                    f32::from(spec.clear[0]) / 255.0,
                    f32::from(spec.clear[1]) / 255.0,
                    f32::from(spec.clear[2]) / 255.0,
                    f32::from(spec.clear[3]) / 255.0,
                ],
            ));
            self.writes.passes.push(pass);
            self.surfaces.stats_mut().surface_passes += 1;
        } else {
            self.writes.passes.push(PlannedPass {
                target: Some(PlannedTarget::Surface(out.id)),
                clear: wgpu::Color {
                    r: f64::from(spec.clear[0]) / 255.0,
                    g: f64::from(spec.clear[1]) / 255.0,
                    b: f64::from(spec.clear[2]) / 255.0,
                    a: f64::from(spec.clear[3]) / 255.0,
                },
                load: false,
                batch_exact: items,
                ..PlannedPass::default()
            });
            self.surfaces.stats_mut().surface_passes += 1;
        }

        for &(alpha_only, rgba, region) in &spec.paints {
            let (x, y, x2, y2) = region.unwrap_or_else(|| (0, 0, i64::from(width) - 1, i64::from(height) - 1));
            let (left, w) = paint_axis(x, x2, width);
            let (top, h) = paint_axis(y, y2, height);
            if w == 0 || h == 0 {
                continue;
            }
            self.pipelines
                .ensure_render(self.ctx, RenderKey::Paint { alpha_only })?;
            let color_f = rgba.map(|v| f32::from(v) / 255.0);
            self.pipelines.ensure_paint_bind_group(self.ctx, alpha_only, color_f)?;
            let first_vertex = self.writes.vertices.len() as u32;
            push_quad(
                self.writes.vertices,
                width,
                height,
                QuadRectU32 {
                    x: f64::from(left),
                    y: f64::from(top),
                    width: w,
                    height: h,
                    alpha: 1.0,
                },
            );
            let mut paint_pass = PlannedPass {
                target: Some(PlannedTarget::Commands),
                ..PlannedPass::default()
            };
            paint_pass.paints.push(PaintCmd {
                target_id: out.id,
                alpha_only,
                color: color_f.map(f32::to_bits),
                first_vertex,
            });
            self.writes.passes.push(paint_pass);
            self.surfaces.stats_mut().surface_passes += 1;
        }

        Ok(Some(out))
    }
}

fn paint_axis(start: i64, end: i64, limit: u32) -> (u32, u32) {
    if limit == 0 {
        return (0, 0);
    }
    let last = i64::from(limit - 1);
    let left = start.clamp(0, last);
    let right = end.clamp(0, last).saturating_add(1);
    (left as u32, (right - left).max(0) as u32)
}
