use yu_diag::Diag;
use yu_gfx::CompositorFrame;
use yu_gfx::ImageOp;
use yu_gfx::LayerId;
use yu_gfx::error::code;

use crate::core::TextureStore;
use crate::core::report::code_diag;
use crate::wgpu::device::GpuContext;
use crate::wgpu::frame::image::BlitCopyRegion;
use crate::wgpu::frame::image::finish_content;
use crate::wgpu::frame::image::push_blit;
use crate::wgpu::frame::passes::PlannedPass;
use crate::wgpu::frame::passes::PlannedTarget;
use crate::wgpu::frame::passes::SurfaceWrites;
use crate::wgpu::frame::source_asset_key;
use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::textures::TextureCache;

pub(crate) struct GeometryOpTarget<'p, 'w> {
    pub writes: &'p mut SurfaceWrites<'w>,
    pub target: &'p LayerId,
    pub image: &'p ImageOp,
    pub base: Content,
}

pub(crate) fn apply_geometry_ops(
    ctx: &GpuContext,
    frame: &CompositorFrame,
    textures: &mut TextureStore,
    gpu: &TextureCache,
    surfaces: &mut LayerSurfaces,
    contents: &mut Contents,
    params: GeometryOpTarget<'_, '_>,
) -> Result<(), Diag> {
    let GeometryOpTarget {
        writes,
        target,
        image,
        base,
    } = params;
    if image.action.is_resize() {
        let (x, y, x2, y2) = (
            image.x.unwrap_or(0.0).round() as i64,
            image.y.unwrap_or(0.0).round() as i64,
            image.x2.unwrap_or(0.0).round() as i64,
            image.y2.unwrap_or(0.0).round() as i64,
        );
        let new_w = i64::from(base.width) + x + x2;
        let new_h = i64::from(base.height) + y + y2;
        if new_w < 1 || new_h < 1 {
            return Err(code_diag("gfx.imageop.resize.invalid"));
        }
        if new_w > 0x2000 {
            return Err(code_diag("gfx.imageop.resize.too_large"));
        }
        let (new_w, new_h) = (new_w as u32, new_h as u32);
        let out = surfaces.acquire(ctx, new_w, new_h, "resize surface")?;
        writes.remember(&out);
        let mut pass = PlannedPass {
            target: Some(PlannedTarget::Commands),
            ..PlannedPass::default()
        };

        pass.clear_colors
            .push((out.id, [128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0, 0.0]));
        writes.passes.push(pass);
        let (sx0, sy0) = ((-x).max(0), (-y).max(0));
        let (dx0, dy0) = (x.max(0), y.max(0));
        let copy_w = (i64::from(base.width) - sx0).min(i64::from(new_w) - dx0);
        let copy_h = (i64::from(base.height) - sy0).min(i64::from(new_h) - dy0);
        if copy_w > 0 && copy_h > 0 {
            push_blit(
                writes,
                "resize",
                &base.tex,
                &out,
                BlitCopyRegion {
                    src_origin: (sx0 as u32, sy0 as u32),
                    dst_origin: (dx0 as u32, dy0 as u32),
                    width: copy_w as u32,
                    height: copy_h as u32,
                },
            )?;
        }
        surfaces.stats_mut().blits += 1;
        let content = finish_content(surfaces, out, new_w, new_h, base.display, None);
        surfaces.set_content(target, content.clone());
        contents.insert(target.clone(), content);
        return Ok(());
    }
    if image.action.is_trim() {
        let set = image.set.as_ref().and_then(|value| value.as_int()).unwrap_or(0);
        let (width, height) = (base.width, base.height);

        let asset_key = source_asset_key(frame, target).or_else(|| {
            let key = gpu.asset_key_for_id(base.tex.id)?;
            textures.resident(key).then_some(key)
        });
        let bounds = match asset_key {
            Some(key) => match textures.trim_bounds(key, set) {
                Some(b) => (i64::from(b.0), i64::from(b.1), i64::from(b.2), i64::from(b.3)),

                None => return Ok(()),
            },
            None => {
                let key = (base.tex.id, base.hash, set);
                if let Some(hit) = surfaces.content_trim_bounds(key) {
                    let Some(b) = hit else {
                        return Ok(());
                    };
                    b
                } else {
                    let bounds = crate::wgpu::readback::trim_bounds(ctx, &base.tex.texture, width, height, set)?;
                    surfaces.stats_mut().cpu_fallbacks += 1;
                    surfaces.set_content_trim_bounds(
                        key,
                        bounds.map(|(x0, y0, x1, y1)| (i64::from(x0), i64::from(y0), i64::from(x1), i64::from(y1))),
                    );
                    let Some(b) = bounds else {
                        return Ok(());
                    };
                    (i64::from(b.0), i64::from(b.1), i64::from(b.2), i64::from(b.3))
                }
            }
        };
        let (x0, y0, x1, y1) = bounds;
        let (new_w, new_h) = ((x1 - x0 + 1) as u32, (y1 - y0 + 1) as u32);
        let out = surfaces.acquire(ctx, new_w, new_h, "trim surface")?;
        writes.remember(&out);
        let mut pass = PlannedPass {
            target: Some(PlannedTarget::Commands),
            ..PlannedPass::default()
        };
        pass.clear_targets.push(out.id);
        writes.passes.push(pass);
        push_blit(
            writes,
            "trim",
            &base.tex,
            &out,
            BlitCopyRegion {
                src_origin: (x0 as u32, y0 as u32),
                dst_origin: (0, 0),
                width: new_w,
                height: new_h,
            },
        )?;
        surfaces.stats_mut().blits += 1;
        let content = finish_content(surfaces, out, new_w, new_h, None, None);
        surfaces.set_content(target, content.clone());
        contents.insert(target.clone(), content);
        return Ok(());
    }
    Err(code_diag(code::IMAGEOP_UNSUPPORTED))
}
