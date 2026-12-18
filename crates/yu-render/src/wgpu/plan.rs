mod plan;
pub(super) use plan::{plan, plan_reads, prepare_frozen};
use plan::{MergePatches, SnapshotDedupKey};
mod pixels;
use pixels::apply_image;
mod image;
use image::{
    finish_content, materialize, merge_patch_rect, push_blit, resolve_source, resolve_target_base,
    texref_token,
};
mod copy;
use copy::{apply_copy, crop_texture, materialize_snapshot_copy};
mod text;
use text::{
    apply_text, base_token_of, content_cpu, image_signature, source_with_texts,
    text_images_for_draws,
};

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use crate::core::{
    RenderPhases, RenderReport, Surface, TextComposer, Texture, TextureStore, SOLID_BLACK_PX,
    SOLID_EMPTY,
};
use yu_diag::Diag;
use yu_gfx::{
    Clear, CompositorFrame, CopyId, CopyOp, CopySource, ImageAction, ImageOp, ImageTargetBase,
    Layer, LayerId, Op, OpStatus, PassTarget, ScreenSnapshot, TextureRef,
};

use crate::wgpu::device::{code, GpuContext};
use crate::wgpu::passes::{
    clear_color, group_surface_size, hash_rgba, live_snapshots, merge_text_stats, note_text_diag,
    push_quad, Accum, AuxPipeline, BlitCmd, FramePlan, PaintCmd, PlannedPass, PlannedTarget,
    Planner, SurfaceWrites,
};
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::surfaces::{Content, Contents, LayerSurfaces, TexRef};
use crate::wgpu::textures::{DeferredSnapshot, TargetSet, TextureCache, Vertex};

fn pass_trace() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("YU_PASS_TRACE").is_some())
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
            gpu.shared(gpu_id)
                .ok_or_else(|| "gpu.asset_missing".to_string())?
        }
        TextureRef::Asset(key) => {
            let gpu_id = gpu
                .ensure_asset(ctx, textures, key)
                .map_err(|diag| diag.code.to_string())?;
            gpu.shared(gpu_id)
                .ok_or_else(|| "gpu.asset_missing".to_string())?
        }
        TextureRef::SolidBlack1x1 => {
            let gpu_id = gpu
                .ensure_solid_color(ctx, fill.unwrap_or(blank))
                .map_err(|diag| diag.code.to_string())?;
            let uploaded = gpu
                .get(gpu_id)
                .ok_or_else(|| "gpu.solid_missing".to_string())?;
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

impl TextUploads {}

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
