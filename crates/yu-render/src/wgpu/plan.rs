mod build;
pub(in crate::wgpu) use build::plan;
pub(in crate::wgpu) use build::plan_reads;
mod merge;
mod prepare_frozen;
use merge::MergePatches;
use merge::SnapshotDedupKey;
use merge::dead_full_writes;
pub(in crate::wgpu) use prepare_frozen::prepare_frozen;
mod pixels;
use pixels::apply_image;
mod image;
use image::finish_content;
use image::materialize;
use image::merge_patch_rect;
use image::push_blit;
use image::resolve_source;
use image::resolve_target_base;
use image::texref_token;
mod copy;
use copy::apply_copy;
use copy::crop_texture;
use copy::materialize_snapshot_copy;
mod text;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use text::apply_text;
use text::base_token_of;
use text::content_cpu;
use text::image_signature;
use text::source_with_texts;
use text::text_images_for_draws;
use yu_diag::Diag;
use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;
use yu_gfx::CopyOp;
use yu_gfx::CopySource;
use yu_gfx::ImageAction;
use yu_gfx::ImageOp;
use yu_gfx::ImageTargetBase;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::Op;
use yu_gfx::OpStatus;
use yu_gfx::PassTarget;
use yu_gfx::ScreenSnapshot;
use yu_gfx::TextureRef;

use crate::core::RenderPhases;
use crate::core::RenderReport;
use crate::core::SOLID_BLACK_PX;
use crate::core::SOLID_EMPTY;
use crate::core::Surface;
use crate::core::TextComposer;
use crate::core::Texture;
use crate::core::TextureStore;
use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::passes::Accum;
use crate::wgpu::passes::AuxPipeline;
use crate::wgpu::passes::BlitCmd;
use crate::wgpu::passes::FramePlan;
use crate::wgpu::passes::PaintCmd;
use crate::wgpu::passes::PlannedPass;
use crate::wgpu::passes::PlannedTarget;
use crate::wgpu::passes::Planner;
use crate::wgpu::passes::SurfaceWrites;
use crate::wgpu::passes::clear_color;
use crate::wgpu::passes::group_surface_size;
use crate::wgpu::passes::hash_rgba;
use crate::wgpu::passes::live_snapshots;
use crate::wgpu::passes::merge_text_stats;
use crate::wgpu::passes::note_text_diag;
use crate::wgpu::passes::push_quad;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::DeferredSnapshot;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;
use crate::wgpu::textures::Vertex;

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
    id: &LayerId,
    texture: &TextureRef,
    fill: Option<[u8; 4]>,

    blank: [u8; 4],
    bases: &mut BTreeMap<(LayerId, u64), Rc<TexRef>>,
) -> Result<Rc<TexRef>, String> {
    let key = (
        id.clone(),
        texref_token(texture) ^ fill_token(fill) ^ fill_token(Some(blank)).rotate_left(17),
    );
    if let Some(hit) = bases.get(&key) {
        return Ok(hit.clone());
    }
    let tex: Rc<TexRef> = match texture {
        TextureRef::Movie { asset, frame } => {
            let gpu_id = gpu
                .ensure_movie(ctx, textures, asset, *frame)
                .map_err(|diag| diag.code.to_string())?;
            gpu.shared(gpu_id).ok_or_else(|| "gpu.asset_missing".to_string())?
        }
        TextureRef::Asset(key) => {
            let gpu_id = gpu
                .ensure_asset(ctx, textures, key)
                .map_err(|diag| diag.code.to_string())?;
            gpu.shared(gpu_id).ok_or_else(|| "gpu.asset_missing".to_string())?
        }
        TextureRef::SolidBlack1x1 => {
            let gpu_id = gpu
                .ensure_solid_color(ctx, fill.unwrap_or(blank))
                .map_err(|diag| diag.code.to_string())?;
            let uploaded = gpu.get(gpu_id).ok_or_else(|| "gpu.solid_missing".to_string())?;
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
            .ok_or_else(|| "gfx.copy.source.snapshot_missing".to_string())?,
        TextureRef::Offscreen(group) => targets
            .offscreen(group)
            .map(TexRef::from_target)
            .map(Rc::new)
            .ok_or_else(|| "gfx.copy.source.offscreen_missing".to_string())?,
        TextureRef::None => return Err("gfx.copy.source.texture_none".to_string()),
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
struct TextGpuStats {
    layers: u64,
    glyphs: u64,
    draws: u64,
    cached: u64,
    fallback: u64,
}

#[derive(Default, Clone, Copy)]
struct CpuBaseInfo {
    readback_us: u64,
    readbacks: u64,
    asset_us: u64,
    asset_bytes: u64,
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
        TextureRef::Asset(key) if !key.is_empty() => Some(key.as_slice()),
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
