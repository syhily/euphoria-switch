use std::rc::Rc;

use yu_diag::Diag;
use yu_gfx::CompositorFrame;
use yu_gfx::ImageOp;
use yu_gfx::LayerId;

use crate::core::TextureStore;
use crate::core::report::code_diag;
use crate::wgpu::LayerSurfaces;
use crate::wgpu::device::GpuContext;
use crate::wgpu::plan::source_asset_key;
use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TextureCache;

pub(crate) struct ScaleOpRequest<'p> {
    pub target: &'p LayerId,
    pub image: &'p ImageOp,
    pub source: Content,
    pub force_bilinear_scale: bool,
    pub region: Option<(f64, f64, f64, f64)>,
}

pub(crate) fn apply_scale_op(
    ctx: &GpuContext,
    frame: &CompositorFrame,
    textures: &mut TextureStore,
    gpu: &mut TextureCache,
    surfaces: &mut LayerSurfaces,
    contents: &mut Contents,
    params: ScaleOpRequest<'_>,
) -> Result<bool, Diag> {
    let ScaleOpRequest {
        target,
        image,
        source,
        force_bilinear_scale,
        region,
    } = params;
    {
        if image.action.is_scale() {
            let (Some(dw), Some(dh)) = (image.sx, image.sy) else {
                return Err(code_diag("gfx.imageop.size.missing"));
            };
            if dw <= 0.0 || dh <= 0.0 || dw < 1.0 || dh < 1.0 {
                return Ok(true);
            }
            if image.region_from_fixed {
                let hundredths = |value: f64| (value * 100.0).round() as i64;
                let asset = source_asset_key(frame, &image.source).and_then(|key| textures.resolve_shared(key).ok());
                if let Some(asset) = asset {
                    let scaled = crate::core::scale_region_hundredths(
                        &asset,
                        dw.round() as u32,
                        dh.round() as u32,
                        [
                            hundredths(image.x.unwrap_or(0.0)),
                            hundredths(image.y.unwrap_or(0.0)),
                            hundredths(image.x2.unwrap_or(0.0)),
                            hundredths(image.y2.unwrap_or(0.0)),
                        ],
                        yu_gfx::ScaleProfile::default(),
                    );
                    let id = gpu.upload(ctx, scaled.width, scaled.height, &scaled.rgba, "fixed-region scale")?;
                    let uploaded = gpu.get(id).ok_or_else(|| code_diag("gpu.upload_missing"))?;
                    let tex = Rc::new(TexRef {
                        id,
                        width: uploaded.width,
                        height: uploaded.height,
                        texture: uploaded.texture.clone(),
                        view: uploaded.view.clone(),
                    });
                    let content = Content::identity(tex, surfaces.bump_hash());
                    contents.remove(target);
                    surfaces.set_content(target, content.clone());
                    contents.insert(target.clone(), content);
                    return Ok(true);
                }
            }
            let uv = match region {
                Some((x0, y0, x1, y1)) => {
                    let sw = source.width.max(1) as f64;
                    let sh = source.height.max(1) as f64;
                    let outer = [
                        (x0 / sw) as f32,
                        (y0 / sh) as f32,
                        ((x1 + 1.0) / sw) as f32,
                        ((y1 + 1.0) / sh) as f32,
                    ];
                    LayerSurfaces::compose_uv(source.uv, outer)
                }
                None => source.uv,
            };
            let hash = surfaces.bump_hash();
            let content = Content {
                tex: source.tex,
                uv,
                width: dw.round() as u32,
                height: dh.round() as u32,
                bilinear: image.action.is_bilinear_scale() || force_bilinear_scale,
                display: Some((dw, dh)),
                hash,
            };

            contents.remove(target);
            surfaces.set_sampled(target, content.clone());
            contents.insert(target.clone(), content);
            return Ok(true);
        }
    }
    Ok(false)
}
