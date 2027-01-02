use std::collections::BTreeMap;
use std::collections::HashMap;

use yu_diag::Diag;
use yu_gfx::CompositorFrame;
use yu_gfx::HoldKind;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::Pixels;
use yu_gfx::error::code;

use crate::core::TextComposer;
use crate::core::TextureStore;
use crate::core::text::LayerComposeInput;
use crate::core::text::text_images_for_draws;
use crate::wgpu::device::GpuContext;
use crate::wgpu::frame::TextUploads;
use crate::wgpu::frame::content::SourceContext;
use crate::wgpu::frame::content::finish_content;
use crate::wgpu::frame::content::resolve_source;
use crate::wgpu::frame::passes::Accum;
use crate::wgpu::frame::passes::merge_text_stats;
use crate::wgpu::frame::passes::note_text_diag;
use crate::wgpu::frame::text::AssetBaseCaches;
use crate::wgpu::frame::text::asset_identity_base;
use crate::wgpu::frame::text::content_cpu;
use crate::wgpu::frame::text::layer_gpu::try_gpu_text_layer;
use crate::wgpu::frame::text::text_signature;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::GpuPixels;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;

pub(super) struct TextLayerInput<'a> {
    pub(super) id: LayerId,
    pub(super) frame: &'a CompositorFrame,
    pub(super) layers: &'a HashMap<&'a LayerId, &'a Layer>,
    pub(super) textures: &'a mut TextureStore,
    pub(super) gpu: &'a mut TextureCache,
    pub(super) pipelines: &'a mut PipelineCache,
    pub(super) surfaces: &'a mut LayerSurfaces,
    pub(super) contents: &'a mut Contents,
    pub(super) bases: &'a mut BTreeMap<(LayerId, u64), GpuPixels>,
    pub(super) text_uploads: &'a mut TextUploads,
    pub(super) text: &'a mut TextComposer,
    pub(super) acc: &'a mut Accum,
    pub(super) targets: &'a TargetSet,
    pub(super) text_gpu: Option<&'a mut crate::wgpu::text_gpu::TextGpuRenderer>,
    pub(super) passes: &'a mut Vec<crate::wgpu::frame::passes::PlannedPass>,
    pub(super) vertices: &'a mut Vec<crate::wgpu::textures::Vertex>,
    pub(super) views: &'a mut rustc_hash::FxHashMap<u64, wgpu::TextureView>,
    pub(super) textures_map: &'a mut rustc_hash::FxHashMap<u64, wgpu::Texture>,
    pub(super) draws_by_target: &'a HashMap<&'a LayerId, Vec<&'a yu_gfx::TextDraw>>,
    pub(super) ctx: &'a GpuContext,
}

pub(super) fn apply_text_for_layer(input: TextLayerInput<'_>) {
    let TextLayerInput {
        id,
        frame,
        layers,
        textures,
        gpu,
        pipelines,
        surfaces,
        contents,
        bases,
        text_uploads,
        text,
        acc,
        targets,
        text_gpu,
        passes,
        vertices,
        views,
        textures_map,
        draws_by_target,
        ctx,
    } = input;
    let Some(layer) = layers.get(&id).copied() else {
        note_text_diag(acc, format!("text.layer_missing: {}", id.display()));
        return;
    };
    if !layer.visible {
        return;
    }
    let draws: &[&yu_gfx::TextDraw] = draws_by_target.get(&id).map_or(&[], Vec::as_slice);
    let layout = frame.text_layout.as_ref().filter(|l| l.target.as_ref() == Some(&id));
    let revision = frame.text_revisions.get(&id).copied().unwrap_or(0);
    let mut raw = match surfaces
        .raw_content(&id)
        .or_else(|| contents.for_layer(&id, &layer.texture).cloned())
    {
        Some(content) => content,
        None => {
            match resolve_source(
                &mut SourceContext {
                    ctx,
                    layers,
                    textures: &mut *textures,
                    gpu: &mut *gpu,
                    targets,
                    bases: &mut *bases,
                },
                &id,
                None,
                code::COPY_SOURCE_GONE,
            ) {
                Ok(content) => content,
                Err(reason) => {
                    note_text_diag(acc, format!("text.layer_base: {reason}"));
                    return;
                }
            }
        }
    };
    if matches!(layer.texture, yu_gfx::TextureRef::SolidBlack1x1)
        && let Some(size) = layer.image_size()
        && size.width > 0
        && size.height > 0
        && (raw.width != size.width || raw.height != size.height)
    {
        raw.width = size.width;
        raw.height = size.height;
        raw.bilinear = false;
    }
    if raw.width == 0 || raw.height == 0 {
        note_text_diag(acc, "text.layer_base: text.layer_size_unknown".to_string());
        return;
    }
    let dims = (raw.width, raw.height);
    let signature = text_signature(draws, layout, dims);
    let (cached_rev, cached_sig, cached_raw) = surfaces.text_state(&id);
    if cached_sig == signature && cached_rev == revision && cached_raw == raw.hash {
        if let Some(content) = surfaces.content(&id) {
            contents.insert(id, content.shared(yu_gfx::HoldKind::LiveSurface));
        }
        return;
    }
    let base_key = raw.hash;
    let has_image_glyph = draws.iter().any(|draw| draw.image.is_some());
    let Some(()) = try_gpu_text_layer(crate::wgpu::frame::text::layer_gpu::GpuTextLayerInput {
        acc,
        base_key: &base_key,
        contents,
        ctx,
        dims: &dims,
        draws,
        has_image_glyph: &has_image_glyph,
        id: &id,
        layout: &layout,
        raw: &raw,
        revision: &revision,
        signature: &signature,
        surfaces,
        text,
        text_gpu,
        passes,
        vertices,
        views,
        textures_map,
        pipelines,
    }) else {
        return;
    };

    let cpu_base: Result<Pixels, Diag> = if let Some(hit) = text.cached_base(&id, base_key) {
        Ok(hit)
    } else if let Some(asset) = asset_identity_base(
        ctx,
        layers,
        AssetBaseCaches {
            textures,
            gpu,
            targets,
            bases,
        },
        &id,
        &raw,
    ) {
        text.store_base(&id, base_key, &asset);
        Ok(asset)
    } else {
        match content_cpu(ctx, layers, textures, contents, &id, &raw) {
            Ok(texture) => {
                let texture = Pixels::new_as(texture, HoldKind::LiveSurface);
                text.store_base(&id, base_key, &texture);
                Ok(texture)
            }
            Err(reason) => Err(reason),
        }
    };
    let images = text_images_for_draws(textures, draws);
    let image_missing = draws.iter().any(|draw| {
        draw.image
            .as_ref()
            .is_some_and(|image| !images.contains_key(&image.asset))
    });
    let image_draws = draws.iter().filter(|draw| draw.image.is_some()).count();
    if image_draws > 0 {
        log::debug!(
            target : "yu-render",
            "[text-image] layer={} draws={} image_draws={} assets={}", id.display(),
            draws.len(), image_draws, images.len()
        );
    }
    let composed = text.compose_layer_cached_assets(
        &id,
        revision,
        LayerComposeInput {
            base_key: raw.hash,
            base_dims: dims,
            draws,
            layout,
        },
        &images,
        || cpu_base,
    );
    let (composed, stats) = match composed {
        Ok(value) => value,
        Err(reason) => {
            note_text_diag(acc, format!("text.layer_base: {reason}"));
            return;
        }
    };
    if image_draws > 0 {
        log::debug!(
            target : "yu-render",
            "[text-image] composed={} draws={} glyphs={} missing={} diags={:?}", composed
            .is_some(), stats.draws, stats.glyphs, stats.missing, stats.diags
        );
    }
    merge_text_stats(acc, stats);
    let Some(composed) = composed else {
        if !image_missing {
            surfaces.note_text_baked(&id, revision, signature, raw.hash);
        }
        return;
    };
    let existing = text_uploads.layers.get(&id).map(|(hash, tex)| (*hash, tex.share()));
    let old_upload = existing.as_ref().map(|(_, tex)| tex.id);
    let (tex, cache_hash): (GpuPixels, Option<u64>) = match existing {
        Some((hash, tex))
            if hash == composed.hash
                && tex.width == composed.texture.get().width
                && tex.height == composed.texture.get().height =>
        {
            (tex, None)
        }
        Some((hash, tex))
            if composed.dirty.is_some()
                && !targets.holds_snapshot_texture(tex.id)
                && composed.prev_hash == Some(hash)
                && tex.width == composed.texture.get().width
                && tex.height == composed.texture.get().height =>
        {
            let rect = composed.dirty.expect("dirty checked above");
            let stride = composed.texture.get().width as usize * 4;
            let offset = rect.y0 as usize * stride + rect.x0 as usize * 4;
            let width = rect.x1 - rect.x0;
            let height = rect.y1 - rect.y0;
            ctx.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: rect.x0,
                        y: rect.y0,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &composed.texture.get().rgba[offset..],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride as u32),
                    rows_per_image: Some(height),
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
            gpu.bump(tex.id);
            (tex, Some(composed.hash))
        }
        _ => {
            let id_upload = match gpu.upload(
                ctx,
                composed.texture.get().width,
                composed.texture.get().height,
                &composed.texture.get().rgba,
                "text layer",
            ) {
                Ok(id) => id,
                Err(diag) => {
                    note_text_diag(acc, format!("text.layer_base: {} {}", diag.code, diag.detail));
                    return;
                }
            };
            let uploaded = gpu.get(id_upload).expect("uploaded text texture exists");
            let tex = GpuPixels::new_as(
                TexRef {
                    id: id_upload,
                    width: uploaded.width,
                    height: uploaded.height,
                    texture: uploaded.texture.clone(),
                    view: uploaded.view.clone(),
                },
                HoldKind::LiveSurface,
            );
            if let Some(old_id) = old_upload {
                gpu.remove(old_id, pipelines);
            }
            (tex, Some(composed.hash))
        }
    };
    if let Some(hash) = cache_hash {
        text_uploads
            .layers
            .insert(id.clone(), (hash, tex.share_as(HoldKind::LiveSurface)));
    }
    let content = finish_content(surfaces, tex, dims.0, dims.1, raw.display, None);
    surfaces.set_text_content(
        &id,
        content.shared(yu_gfx::HoldKind::LiveSurface),
        raw.shared(yu_gfx::HoldKind::LiveSurface),
    );
    if !image_missing {
        surfaces.note_text_baked(&id, revision, signature, raw.hash);
    }
    contents.insert(id, content);
}
