mod build;
pub(crate) mod content;
pub(crate) mod passes;
mod prepare_frozen;

pub(crate) mod text;

use std::collections::BTreeMap;

pub(in crate::wgpu) use build::PlanInput;
pub(crate) use build::PlanScratch;
pub(in crate::wgpu) use build::plan;
pub(crate) use passes::ScreenContent;
pub(crate) use passes::ScreenContentInput;
pub(super) use prepare_frozen::prepare_frozen;
use yu_diag::Diag;
use yu_gfx::HoldKind;
use yu_gfx::LayerId;
use yu_gfx::TextureRef;
use yu_gfx::error::code;

use crate::core::TextureStore;
use crate::core::report::code_diag;
use crate::wgpu::device::GpuContext;
use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::GpuPixels;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;

pub(crate) struct ResolveRefRequest<'p> {
    pub id: &'p LayerId,
    pub texture: &'p TextureRef,
    pub fill: Option<[u8; 4]>,
    pub blank: [u8; 4],
}

fn texref_token(texture: &TextureRef) -> u64 {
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

#[track_caller]
pub(crate) fn resolve_ref(
    ctx: &GpuContext,
    kind: HoldKind,
    textures: &mut TextureStore,
    gpu: &mut TextureCache,
    targets: &TargetSet,
    params: ResolveRefRequest<'_>,
    bases: &mut BTreeMap<(LayerId, u64), GpuPixels>,
) -> Result<GpuPixels, Diag> {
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
        return Ok(hit.share_as(kind));
    }
    let tex: GpuPixels = match texture {
        TextureRef::Movie { asset, frame } => {
            let gpu_id = gpu.ensure_movie(ctx, textures, asset, *frame)?;
            gpu.shared(gpu_id, kind).ok_or_else(|| code_diag("gpu.asset_missing"))?
        }
        TextureRef::Asset(key) => {
            let gpu_id = gpu.ensure_asset(ctx, textures, key)?;
            gpu.shared(gpu_id, kind).ok_or_else(|| code_diag("gpu.asset_missing"))?
        }
        TextureRef::SolidBlack1x1 => {
            let gpu_id = gpu.ensure_solid_color(ctx, fill.unwrap_or(blank))?;
            let uploaded = gpu.get(gpu_id).ok_or_else(|| code_diag("gpu.solid_missing"))?;
            GpuPixels::new_as(
                TexRef {
                    id: uploaded.id,
                    width: uploaded.width,
                    height: uploaded.height,
                    texture: uploaded.texture.clone(),
                    view: uploaded.view.clone(),
                },
                kind,
            )
        }
        TextureRef::Snapshot(copy_id) => targets
            .snapshot_shared(*copy_id, kind)
            .ok_or_else(|| code_diag(code::COPY_SNAPSHOT_MISSING))?,
        TextureRef::Offscreen(group) => targets
            .offscreen(group)
            .map(|target| GpuPixels::new_as(TexRef::from_target(target), kind))
            .ok_or_else(|| code_diag("gfx.copy.source.offscreen_missing"))?,
        TextureRef::None => return Err(code_diag("gfx.copy.source.texture_none")),
    };
    bases.insert(key, tex.share_as(HoldKind::Transient));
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

#[derive(Default)]
pub(crate) struct TextUploads {
    layers: BTreeMap<LayerId, (u64, GpuPixels)>,
}

fn text_gpu_identity(revision: u64, signature: u64, raw_hash: u64, base_key: u64) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    fnv_mix(&mut hash, revision);
    fnv_mix(&mut hash, signature);
    fnv_mix(&mut hash, raw_hash);
    fnv_mix(&mut hash, base_key);
    hash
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

pub(crate) fn fnv_mix(hash: &mut u64, value: u64) {
    *hash ^= value;
    *hash = hash.wrapping_mul(0x100_0000_01b3);
}

pub(crate) fn fnv_bytes(hash: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        fnv_mix(hash, u64::from(*byte));
    }
}
