mod resolve;

use std::rc::Rc;

pub(crate) use resolve::SourceContext;
pub(super) use resolve::resolve_source;
pub(super) use resolve::resolve_target_base;
use yu_diag::Diag;
use yu_gfx::TextureRef;
use yu_shader::plan::Program;

use crate::core::report::detail_diag;
use crate::wgpu::device::GpuContext;
use crate::wgpu::passes::AuxPipeline;
use crate::wgpu::passes::BlitCmd;
use crate::wgpu::passes::PlannedPass;
use crate::wgpu::passes::PlannedTarget;
use crate::wgpu::passes::SurfaceWrites;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::pipelines::RenderKey;
use crate::wgpu::plan::content_region;
use crate::wgpu::plan::fnv_bytes;
use crate::wgpu::plan::fnv_mix;
use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;

pub(crate) struct BlitCopyRegion {
    pub src_origin: (u32, u32),
    pub dst_origin: (u32, u32),
    pub width: u32,
    pub height: u32,
}

pub(super) fn texref_token(texture: &TextureRef) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    match texture {
        TextureRef::Movie { asset, frame } => {
            fnv_mix(&mut hash, 6);
            fnv_bytes(&mut hash, asset);
            fnv_mix(&mut hash, u64::from(*frame));
        }
        TextureRef::Asset(key) => {
            fnv_mix(&mut hash, 1);
            fnv_bytes(&mut hash, key);
        }
        TextureRef::SolidBlack1x1 => fnv_mix(&mut hash, 2),
        TextureRef::Snapshot(id) => {
            fnv_mix(&mut hash, 3);
            fnv_mix(&mut hash, id.0);
        }
        TextureRef::Offscreen(id) => {
            fnv_mix(&mut hash, 4);
            fnv_bytes(&mut hash, id.as_bytes());
        }
        TextureRef::None => fnv_mix(&mut hash, 5),
    }
    hash
}

pub(super) fn materialize(
    ctx: &GpuContext,
    pipelines: &mut PipelineCache,
    surfaces: &mut LayerSurfaces,
    writes: &mut SurfaceWrites<'_>,
    content: &Content,
    what: &'static str,
) -> Result<Content, Diag> {
    if content.is_identity() {
        return Ok(content.clone());
    }
    let (x0, y0, x1, y1) = content_region(content);
    let target = surfaces.acquire(ctx, content.width, content.height, what)?;
    pipelines.ensure_render(ctx, RenderKey::Program(Program::Resample))?;
    let bind = pipelines.create_resample_bind_group(
        ctx,
        crate::wgpu::pipelines::ResampleBindGroupRequest {
            view: &content.tex.view,
            region: (x0, y0, x1, y1),
            dst: (content.width, content.height),
            bilinear: content.bilinear,
            map_mode: 0,
            map_table: &[],
        },
    )?;
    writes.fullscreen(&target, bind, AuxPipeline::Resample);
    surfaces.stats_mut().materialized += 1;
    let hash = surfaces.bump_hash();
    Ok(Content {
        tex: target,
        uv: [0.0, 0.0, 1.0, 1.0],
        width: content.width,
        height: content.height,
        bilinear: false,
        display: content.display,
        hash,
    })
}

pub(super) fn merge_patch_rect(
    lower: (u32, u32),
    upper: (u32, u32),
    at: (i32, i32),
) -> Option<((u32, u32), (u32, u32))> {
    let (x, y) = (i64::from(at.0), i64::from(at.1));
    let (x0, y0) = (x.max(0), y.max(0));
    let x1 = (x + i64::from(upper.0)).min(i64::from(lower.0));
    let y1 = (y + i64::from(upper.1)).min(i64::from(lower.1));
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
    let area = u64::from(lower.0) * u64::from(lower.1);
    (u64::from(w) * u64::from(h) <= area / 8).then_some(((x0 as u32, y0 as u32), (w, h)))
}

pub(super) fn push_blit(
    writes: &mut SurfaceWrites<'_>,
    label: &'static str,
    src: &Rc<TexRef>,
    dst: &Rc<TexRef>,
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
    let mut pass = PlannedPass {
        target: Some(PlannedTarget::Commands),
        ..PlannedPass::default()
    };
    pass.blits.push(BlitCmd {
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

pub(super) fn finish_content(
    surfaces: &mut LayerSurfaces,
    tex: Rc<TexRef>,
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
