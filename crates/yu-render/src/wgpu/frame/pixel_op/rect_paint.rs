use yu_diag::Diag;
use yu_gfx::ImageAction;
use yu_gfx::ImageOp;
use yu_gfx::LayerId;
use yu_gfx::TextureRef;

use crate::core::report::code_diag;
use crate::wgpu::frame::image::BlitCopyRegion;
use crate::wgpu::frame::image::SourceContext;
use crate::wgpu::frame::image::finish_content;
use crate::wgpu::frame::image::materialize;
use crate::wgpu::frame::image::push_blit;
use crate::wgpu::frame::image::resolve_target_base;
use crate::wgpu::frame::passes::PaintCmd;
use crate::wgpu::frame::passes::PlannedPass;
use crate::wgpu::frame::passes::PlannedTarget;
use crate::wgpu::frame::passes::QuadRectU32;
use crate::wgpu::frame::passes::push_quad;
use crate::wgpu::frame::pixel_op::PixelOpEnv;
use crate::wgpu::pipelines::RenderKey;

pub(crate) fn apply_rect_paint_ops(
    env: &mut PixelOpEnv<'_, '_>,
    target: &LayerId,
    image: &ImageOp,
    target_fallback: Option<&TextureRef>,
    int_region: Option<(i64, i64, i64, i64)>,
) -> Result<bool, Diag> {
    let PixelOpEnv {
        ctx,
        frame,
        layers,
        textures,
        gpu,
        pipelines,
        targets,
        surfaces,
        contents,
        bases,
        writes,
        ..
    } = env;
    {
        if matches!(
            image.action,
            ImageAction::RectPaint | ImageAction::RectPaint2 | ImageAction::RectPaint3
        ) {
            let Some(set) = image.set.as_ref().and_then(|value| value.as_int()) else {
                return Err(code_diag("gfx.imageop.set.missing"));
            };
            let current = match contents.get(target).cloned() {
                Some(content) => content,
                None => resolve_target_base(
                    &mut SourceContext {
                        ctx,
                        frame,
                        layers,
                        textures,
                        gpu,
                        targets,
                        surfaces,
                        contents,
                        bases,
                    },
                    target,
                    target_fallback,
                    image.target_base.as_ref(),
                    None,
                )?,
            };
            let alpha_only = matches!(image.action, ImageAction::RectPaint2);
            let replaces = int_region.is_none() && !alpha_only;
            let display = current.display;

            let base = if replaces {
                None
            } else {
                Some(materialize(ctx, pipelines, surfaces, writes, &current, "paint base")?)
            };
            let (width, height) = base
                .as_ref()
                .map_or((current.width, current.height), |base| (base.width, base.height));
            let out = surfaces.acquire(ctx, width, height, "paint surface")?;
            writes.remember(&out);
            if !replaces {
                let base = base.as_ref().expect("a partial-layer replace must have a base surface");
                let mut pass = PlannedPass {
                    target: Some(PlannedTarget::Commands),
                    ..PlannedPass::default()
                };
                pass.clear_targets.push(out.id);
                writes.passes.push(pass);
                push_blit(
                    writes,
                    "paint",
                    &base.tex,
                    &out,
                    BlitCopyRegion {
                        src_origin: (0, 0),
                        dst_origin: (0, 0),
                        width,
                        height,
                    },
                )?;
            }
            let (x0, y0, x1, y1) = match int_region {
                Some(region) => region,
                None => (0, 0, i64::from(width) - 1, i64::from(height) - 1),
            };
            let x0 = x0.max(0) as u32;
            let y0 = y0.max(0) as u32;
            let x1 = x1.min(i64::from(width) - 1);
            let y1 = y1.min(i64::from(height) - 1);
            if x1 >= i64::from(x0) && y1 >= i64::from(y0) {
                let (x1, y1) = (x1 as u32, y1 as u32);
                let set = set as u32;
                let color: [f32; 4] = match image.action {
                    ImageAction::RectPaint => [
                        ((set >> 16) & 0xff) as f32 / 255.0,
                        ((set >> 8) & 0xff) as f32 / 255.0,
                        (set & 0xff) as f32 / 255.0,
                        1.0,
                    ],
                    ImageAction::RectPaint2 => [0.0, 0.0, 0.0, (set & 0xff) as f32 / 255.0],
                    _ => [
                        ((set >> 16) & 0xff) as f32 / 255.0,
                        ((set >> 8) & 0xff) as f32 / 255.0,
                        (set & 0xff) as f32 / 255.0,
                        ((set >> 24) & 0xff) as f32 / 255.0,
                    ],
                };
                if replaces {
                    let mut pass = PlannedPass {
                        target: Some(PlannedTarget::Commands),
                        ..PlannedPass::default()
                    };
                    pass.clear_colors.push((out.id, color));
                    writes.passes.push(pass);
                    surfaces.stats_mut().surface_passes += 1;
                } else {
                    pipelines.ensure_render(ctx, RenderKey::Paint { alpha_only })?;
                    pipelines.ensure_paint_bind_group(ctx, alpha_only, color)?;
                    let first_vertex = writes.vertices.len() as u32;
                    push_quad(
                        writes.vertices,
                        width,
                        height,
                        QuadRectU32 {
                            x: f64::from(x0),
                            y: f64::from(y0),
                            width: x1 - x0 + 1,
                            height: y1 - y0 + 1,
                            alpha: 1.0,
                        },
                    );
                    let mut pass = PlannedPass {
                        target: Some(PlannedTarget::Commands),
                        first_vertex,
                        ..PlannedPass::default()
                    };
                    pass.paints.push(PaintCmd {
                        target_id: out.id,
                        alpha_only,
                        color: color.map(f32::to_bits),
                        first_vertex,
                    });
                    writes.passes.push(pass);
                    surfaces.stats_mut().surface_passes += 1;
                }
            }
            let content = finish_content(surfaces, out, width, height, display, None);
            surfaces.set_content(target, content.clone());
            contents.insert(target.clone(), content);
            return Ok(true);
        }
    }
    Ok(false)
}
