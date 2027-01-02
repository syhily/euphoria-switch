use std::collections::BTreeMap;
use std::collections::HashMap;

use yu_diag::Diag;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::TextureRef;

use crate::core::SOLID_EMPTY;
use crate::core::TextureStore;
use crate::core::report::code_diag;
use crate::core::report::detail_diag;
use crate::wgpu::device::GpuContext;
use crate::wgpu::frame::ResolveRefRequest;
use crate::wgpu::frame::fnv_bytes;
use crate::wgpu::frame::fnv_mix;
use crate::wgpu::frame::resolve_ref;
use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::GpuPixels;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;

pub(crate) struct BlitCopyRegion {
    pub src_origin: (u32, u32),
    pub dst_origin: (u32, u32),
    pub width: u32,
    pub height: u32,
}

pub(crate) struct SourceContext<'a> {
    pub(crate) ctx: &'a GpuContext,
    pub(crate) layers: &'a HashMap<&'a LayerId, &'a Layer>,
    pub(crate) textures: &'a mut TextureStore,
    pub(crate) gpu: &'a mut TextureCache,
    pub(crate) targets: &'a TargetSet,
    pub(crate) bases: &'a mut BTreeMap<(LayerId, u64), GpuPixels>,
}

pub(crate) fn resolve_source(
    env: &mut SourceContext<'_>,
    id: &LayerId,
    fallback: Option<&TextureRef>,
    missing: &'static str,
) -> Result<Content, Diag> {
    let SourceContext {
        ctx,
        layers,
        textures,
        gpu,
        targets,
        bases,
    } = env;
    let layer = layers.get(id).copied();
    let texture = match (layer, fallback) {
        (Some(layer), Some(fallback)) if !layer.is_group() && layer.texture != *fallback => fallback,
        (Some(layer), _) if !layer.is_group() => &layer.texture,
        (Some(_), _) => return Err(code_diag("gfx.copy.source.group_unsupported")),
        (None, Some(fallback)) => fallback,
        (None, None) => return Err(code_diag(missing)),
    };
    let tex = resolve_ref(
        ctx,
        yu_gfx::HoldKind::LiveSurface,
        textures,
        gpu,
        targets,
        ResolveRefRequest {
            id,
            texture,
            fill: layer.and_then(|layer| layer.fill),
            blank: SOLID_EMPTY,
        },
        bases,
    )?;
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    fnv_bytes(&mut hash, id.as_bytes());
    fnv_mix(&mut hash, tex.id);

    let (width, height) = match texture {
        TextureRef::SolidBlack1x1 => layer
            .and_then(|layer| layer.image_size())
            .map_or((tex.width, tex.height), |size| (size.width, size.height)),
        _ => (tex.width, tex.height),
    };
    Ok(Content {
        tex,
        uv: [0.0, 0.0, 1.0, 1.0],
        width,
        height,
        bilinear: false,
        display: None,
        hash,
    })
}

pub(crate) fn push_blit(
    writes: &mut crate::wgpu::frame::passes::SurfaceWrites<'_>,
    label: &'static str,
    src: &GpuPixels,
    dst: &GpuPixels,
    params: BlitCopyRegion,
) -> Result<(), Diag> {
    let BlitCopyRegion {
        src_origin,
        dst_origin,
        width,
        height,
    } = params;
    if width == 0 || height == 0 {
        return Ok(());
    }
    if src_origin.0 + width > src.width
        || src_origin.1 + height > src.height
        || dst_origin.0 + width > dst.width
        || dst_origin.1 + height > dst.height
    {
        return Err(detail_diag(
            "gpu.blit.oob",
            format!(
                "{label}: src {}x{} origin {:?} extent {}x{} -> dst {}x{} origin {:?}",
                src.width, src.height, src_origin, width, height, dst.width, dst.height, dst_origin
            ),
        ));
    }
    writes.remember(src);
    writes.remember(dst);
    let mut pass = crate::wgpu::frame::passes::PlannedPass {
        target: Some(crate::wgpu::frame::passes::PlannedTarget::Commands),
        ..crate::wgpu::frame::passes::PlannedPass::default()
    };
    pass.blits.push(crate::wgpu::frame::passes::BlitCmd {
        label,
        source_id: src.id,
        dest_id: dst.id,
        src_origin,
        dst_origin,
        width,
        height,
    });
    writes.passes.push(pass);
    Ok(())
}

pub(crate) fn crop_texture(
    ctx: &GpuContext,
    surfaces: &mut LayerSurfaces,
    writes: &mut crate::wgpu::frame::passes::SurfaceWrites<'_>,
    source: &GpuPixels,
    (out_w, out_h): (u32, u32),
    origin: (u32, u32),
    (width, height): (u32, u32),
) -> Result<GpuPixels, Diag> {
    let out = surfaces.acquire(ctx, out_w, out_h, "copy snapshot")?;
    writes.remember(&out);

    if width < out_w || height < out_h {
        let mut pass = crate::wgpu::frame::passes::PlannedPass {
            target: Some(crate::wgpu::frame::passes::PlannedTarget::Commands),
            ..crate::wgpu::frame::passes::PlannedPass::default()
        };
        pass.clear_targets.push(out.id);
        writes.passes.push(pass);
    }
    if width == 0 || height == 0 {
        return Ok(out);
    }
    push_blit(
        writes,
        "copy",
        source,
        &out,
        BlitCopyRegion {
            src_origin: origin,
            dst_origin: (0, 0),
            width,
            height,
        },
    )?;
    surfaces.stats_mut().blits += 1;
    Ok(out)
}

pub(crate) fn finish_content(
    surfaces: &mut LayerSurfaces,
    tex: GpuPixels,
    width: u32,
    height: u32,
    display: Option<(f64, f64)>,
    bilinear: Option<bool>,
) -> Content {
    let hash = surfaces.bump_hash();
    Content {
        tex,
        uv: [0.0, 0.0, 1.0, 1.0],
        width,
        height,
        bilinear: bilinear.unwrap_or(false),
        display,
        hash,
    }
}
