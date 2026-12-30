use yu_diag::Diag;
use yu_gfx::ImageOp;
use yu_gfx::LayerId;
use yu_shader::plan::Program;

use crate::core::report::code_diag;
use crate::wgpu::LayerSurfaces;
use crate::wgpu::PipelineCache;
use crate::wgpu::device::GpuContext;
use crate::wgpu::passes::AuxPipeline;
use crate::wgpu::passes::SurfaceWrites;
use crate::wgpu::pipelines::RenderKey;
use crate::wgpu::pipelines::ResampleBindGroupRequest;
use crate::wgpu::plan::image::finish_content;
use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::Contents;

pub(crate) struct ScaleOpParams<'a, 'w> {
    pub ctx: &'a GpuContext,
    pub pipelines: &'a mut PipelineCache,
    pub surfaces: &'a mut LayerSurfaces,
    pub contents: &'a mut Contents,
    pub writes: &'a mut SurfaceWrites<'w>,
    pub target: &'a LayerId,
    pub image: &'a ImageOp,
    pub source: &'a Content,
}

struct EmitScaleParams<'a, 'w> {
    ctx: &'a GpuContext,
    pipelines: &'a mut PipelineCache,
    surfaces: &'a mut LayerSurfaces,
    contents: &'a mut Contents,
    writes: &'a mut SurfaceWrites<'w>,
    target: &'a LayerId,
    source: &'a Content,
    dst: (u32, u32),
    map_mode: u32,
    map_table: &'a [i32],
}

pub(crate) fn apply_scale_op(params: ScaleOpParams<'_, '_>) -> Result<bool, Diag> {
    let ScaleOpParams {
        ctx,
        pipelines,
        surfaces,
        contents,
        writes,
        target,
        image,
        source,
    } = params;
    if !image.action.is_scale() {
        return Ok(false);
    }
    let (Some(dw), Some(dh)) = (image.sx, image.sy) else {
        return Err(code_diag("gfx.imageop.size.missing"));
    };
    if dw <= 0.0 || dh <= 0.0 {
        return Ok(true);
    }
    let (dw, dh) = (dw.round() as u32, dh.round() as u32);
    if source.width == 0 || source.height == 0 || dw == 0 || dh == 0 {
        return Ok(true);
    }

    if image.region_from_fixed && image.x.is_some() {
        let hundredths = |value: f64| (value * 100.0).round() as i64;
        let h = [
            hundredths(image.x.unwrap_or(0.0)),
            hundredths(image.y.unwrap_or(0.0)),
            hundredths(image.x2.unwrap_or(0.0)),
            hundredths(image.y2.unwrap_or(0.0)),
        ];
        if h[0] > h[2] || h[1] > h[3] {
            return Ok(true);
        }
        let table = bilinear_table(dw, dh, |x, y| {
            let (ix, fx) = yu_gfx::surface::scale::axis(h[0], h[2], dw, x);
            let (iy, fy) = yu_gfx::surface::scale::axis(h[1], h[3], dh, y);
            [ix as i32, iy as i32, fx as i32, fy as i32]
        });
        return emit_scale(EmitScaleParams {
            ctx,
            pipelines,
            surfaces,
            contents,
            writes,
            target,
            source,
            dst: (dw, dh),
            map_mode: 2,
            map_table: &table,
        });
    }

    let (Some(x), Some(y), Some(x2), Some(y2)) = (image.x, image.y, image.x2, image.y2) else {
        contents.remove(target);
        surfaces.set_sampled(target, source.clone());
        contents.insert(target.clone(), source.clone());
        return Ok(true);
    };

    let tex_w = source.tex.width as f32;
    let tex_h = source.tex.height as f32;
    let base_x0 = (source.uv[0] * tex_w).round() as i64;
    let base_y0 = (source.uv[1] * tex_h).round() as i64;
    let left = base_x0 + x.round() as i64;
    let top = base_y0 + y.round() as i64;
    let right = base_x0 + x2.round() as i64;
    let bottom = base_y0 + y2.round() as i64;

    let (map_mode, map_table) = if image.action.is_bilinear_scale() {
        let table = bilinear_table(dw, dh, |col, row| {
            let (ix, fx) = yu_gfx::surface::scale::axis(left * 100, right * 100, dw, col);
            let (iy, fy) = yu_gfx::surface::scale::axis(top * 100, bottom * 100, dh, row);
            [ix as i32, iy as i32, fx as i32, fy as i32]
        });
        (2u32, table)
    } else {
        let width = (right - left + 1).max(1);
        let height = (bottom - top + 1).max(1);
        let step_x = (width << 16) / i64::from(dw);
        let step_y = (height << 16) / i64::from(dh);
        let mut table = Vec::with_capacity((dw as usize) * (dh as usize) * 4);
        for row in 0..dh {
            let sy = top + ((i64::from(row) * step_y) >> 16);
            for col in 0..dw {
                let sx = left + ((i64::from(col) * step_x) >> 16);
                table.extend_from_slice(&[sx as i32, sy as i32, 0, 0]);
            }
        }
        (1u32, table)
    };
    emit_scale(EmitScaleParams {
        ctx,
        pipelines,
        surfaces,
        contents,
        writes,
        target,
        source,
        dst: (dw, dh),
        map_mode,
        map_table: &map_table,
    })
}

fn bilinear_table(dw: u32, dh: u32, sample: impl Fn(u32, u32) -> [i32; 4]) -> Vec<i32> {
    let mut table = Vec::with_capacity((dw as usize) * (dh as usize) * 4);
    for row in 0..dh {
        for col in 0..dw {
            table.extend_from_slice(&sample(col, row));
        }
    }
    table
}

fn emit_scale(params: EmitScaleParams<'_, '_>) -> Result<bool, Diag> {
    let EmitScaleParams {
        ctx,
        pipelines,
        surfaces,
        contents,
        writes,
        target,
        source,
        dst,
        map_mode,
        map_table,
    } = params;
    let out = surfaces.acquire(ctx, dst.0, dst.1, "scaled surface")?;
    pipelines.ensure_render(ctx, RenderKey::Program(Program::Resample))?;
    let bind = pipelines.create_resample_bind_group(
        ctx,
        ResampleBindGroupRequest {
            view: &source.tex.view,
            region: (0, 0, 0, 0),
            dst,
            bilinear: false,
            map_mode,
            map_table,
        },
    )?;
    writes.fullscreen(&out, bind, AuxPipeline::Resample);
    surfaces.stats_mut().surface_passes += 1;
    let content = finish_content(surfaces, out, dst.0, dst.1, None, None);
    contents.remove(target);
    surfaces.set_sampled(target, content.clone());
    contents.insert(target.clone(), content);
    Ok(true)
}
