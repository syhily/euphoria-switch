mod build;
pub(in crate::wgpu) use build::PlanInput;
pub(crate) use build::PlanScratch;
pub(in crate::wgpu) use build::plan;
pub(in crate::wgpu) use build::plan_reads;

mod merge;
mod prepare_frozen;

pub(crate) use prepare_frozen::FrozenPrepareCaches;
pub(in crate::wgpu) use prepare_frozen::prepare_frozen;

mod image;
mod pixel_op;
mod pixels;
use image::texref_token;
use yu_diag::Diag;

use crate::core::report::code_diag;

mod copy;
mod text;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::rc::Rc;

use text::base_token_of;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;
use yu_gfx::ImageOp;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::TextureRef;
use yu_gfx::error::code;

use crate::core::TextureStore;
use crate::wgpu::device::GpuContext;
use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;

pub(crate) struct ResolveRefRequest<'p> {
    pub id: &'p LayerId,
    pub texture: &'p TextureRef,
    pub fill: Option<[u8; 4]>,
    pub blank: [u8; 4],
}

const SLOW_OP_WARN_US: u64 = 20_000;

const SLOW_OP_TRACE_US: u64 = 5_000;

#[derive(Default)]
pub(super) struct PlanReads {
    snapshots: BTreeSet<CopyId>,
    layers: BTreeSet<LayerId>,
}

fn image_target(image: &ImageOp) -> &LayerId {
    image.target.as_ref().unwrap_or(&image.source)
}

pub(crate) fn resolve_ref(
    ctx: &GpuContext,
    textures: &mut TextureStore,
    gpu: &mut TextureCache,
    targets: &TargetSet,
    params: ResolveRefRequest<'_>,
    bases: &mut BTreeMap<(LayerId, u64), Rc<TexRef>>,
) -> Result<Rc<TexRef>, Diag> {
    let ResolveRefRequest {
        id,
        texture,
        fill,
        blank,
    } = params;
    let key = (
        id.clone(),
        texref_token(texture) ^ fill_token(fill) ^ fill_token(Some(blank)).rotate_left(17),
    );
    if let Some(hit) = bases.get(&key) {
        return Ok(hit.clone());
    }
    let tex: Rc<TexRef> = match texture {
        TextureRef::Movie { asset, frame } => {
            let gpu_id = gpu.ensure_movie(ctx, textures, asset, *frame)?;
            gpu.shared(gpu_id).ok_or_else(|| code_diag("gpu.asset_missing"))?
        }
        TextureRef::Asset(key) => {
            let gpu_id = gpu.ensure_asset(ctx, textures, key)?;
            gpu.shared(gpu_id).ok_or_else(|| code_diag("gpu.asset_missing"))?
        }
        TextureRef::SolidBlack1x1 => {
            let gpu_id = gpu.ensure_solid_color(ctx, fill.unwrap_or(blank))?;
            let uploaded = gpu.get(gpu_id).ok_or_else(|| code_diag("gpu.solid_missing"))?;
            Rc::new(TexRef {
                id: uploaded.id,
                width: uploaded.width,
                height: uploaded.height,
                texture: uploaded.texture.clone(),
                view: uploaded.view.clone(),
            })
        }
        TextureRef::Snapshot(copy_id) => targets
            .snapshot(*copy_id)
            .cloned()
            .ok_or_else(|| code_diag(code::COPY_SNAPSHOT_MISSING))?,
        TextureRef::Offscreen(group) => targets
            .offscreen(group)
            .map(TexRef::from_target)
            .map(Rc::new)
            .ok_or_else(|| code_diag("gfx.copy.source.offscreen_missing"))?,
        TextureRef::None => return Err(code_diag("gfx.copy.source.texture_none")),
    };
    bases.insert(key, tex.clone());
    Ok(tex)
}

fn fill_token(fill: Option<[u8; 4]>) -> u64 {
    let Some(px) = fill else { return 0 };
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in px {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

fn snapshot_content(id: CopyId, tex: Rc<TexRef>) -> Content {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    fnv_mix(&mut hash, id.0);
    fnv_mix(&mut hash, tex.id);
    Content::identity(tex, hash)
}

#[derive(Default)]
pub(crate) struct TextUploads {
    layers: BTreeMap<LayerId, (u64, Rc<TexRef>)>,
}

fn text_gpu_identity(revision: u64, signature: u64, raw_hash: u64, base_key: u64) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    fnv_mix(&mut hash, revision);
    fnv_mix(&mut hash, signature);
    fnv_mix(&mut hash, raw_hash);
    fnv_mix(&mut hash, base_key);
    hash
}

#[derive(Default, Clone, Copy)]
pub(crate) struct CpuBaseInfo {
    pub(crate) readback_us: u64,
    pub(crate) readbacks: u64,
}

const SOURCE_TEXT_SUFFIX: &[u8] = b"\0#t";

fn content_region(content: &Content) -> (i64, i64, i64, i64) {
    let w = content.tex.width as f32;
    let h = content.tex.height as f32;
    let x0 = (content.uv[0] * w).round() as i64;
    let y0 = (content.uv[1] * h).round() as i64;
    let x1 = ((content.uv[2] * w).round() as i64 - 1).max(x0);
    let y1 = ((content.uv[3] * h).round() as i64 - 1).max(y0);
    (x0, y0, x1, y1)
}

fn source_asset_key<'a>(frame: &'a CompositorFrame, id: &LayerId) -> Option<&'a [u8]> {
    let layer = frame.layers.iter().find(|layer| &layer.id == id)?;
    match &layer.texture {
        TextureRef::Asset(key) if !key.is_empty() => Some(&key[..]),
        _ => None,
    }
}

fn fnv_mix(hash: &mut u64, value: u64) {
    *hash ^= value;
    *hash = hash.wrapping_mul(0x100_0000_01b3);
}

fn fnv_bytes(hash: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        fnv_mix(hash, u64::from(*byte));
    }
}

fn base_token(
    frame: &CompositorFrame,
    targets: &TargetSet,
    layers: &HashMap<&LayerId, &Layer>,
    id: &LayerId,
    fallback: Option<&TextureRef>,
) -> u64 {
    base_token_of(frame, targets, id, layers.get(id).copied(), fallback)
}
