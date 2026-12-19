use std::collections::BTreeMap;
use std::collections::HashMap;
use std::rc::Rc;

use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyOp;
use yu_gfx::CopySource;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::PassTarget;
use yu_gfx::TextureRef;

use crate::core::SOLID_EMPTY;
use crate::core::Surface;
use crate::core::TextComposer;
use crate::core::TextureStore;
use crate::wgpu::device::GpuContext;
use crate::wgpu::passes::Accum;
use crate::wgpu::passes::SurfaceWrites;
use crate::wgpu::passes::group_surface_size;
use crate::wgpu::passes::merge_text_stats;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::plan::PlanReads;
use crate::wgpu::plan::base_token;
use crate::wgpu::plan::copy::CopyPassInput;
use crate::wgpu::plan::copy::backbuffer_content;
use crate::wgpu::plan::copy::compose_copy_pass;
use crate::wgpu::plan::copy::materialize_snapshot_copy;
use crate::wgpu::plan::copy::screen_snapshot_content::screen_snapshot_content;
use crate::wgpu::plan::image::SourceContext;
use crate::wgpu::plan::image::resolve_source;
use crate::wgpu::plan::merge::SnapshotDedupKey;
use crate::wgpu::plan::resolve_ref;
use crate::wgpu::plan::snapshot_content;
use crate::wgpu::plan::text::content_cpu;
use crate::wgpu::plan::text::text_images_for_draws;
use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::DeferredSnapshot;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;
pub(crate) struct CopyInput<'a, 'w> {
    pub(crate) ctx: &'a GpuContext,
    pub(crate) frame: &'a CompositorFrame,
    pub(crate) layers: &'a HashMap<&'a LayerId, &'a Layer>,
    pub(crate) textures: &'a mut TextureStore,
    pub(crate) gpu: &'a mut TextureCache,
    pub(crate) pipelines: &'a mut PipelineCache,
    pub(crate) targets: &'a mut TargetSet,
    pub(crate) surfaces: &'a mut LayerSurfaces,
    pub(crate) contents: &'a mut Contents,
    pub(crate) bases: &'a mut BTreeMap<(LayerId, u64), Rc<TexRef>>,
    pub(crate) writes: &'a mut SurfaceWrites<'w>,
    pub(crate) backbuffer: Option<&'a Surface>,
    pub(crate) backbuffer_gpu: &'a mut Option<(u64, u64)>,
    pub(crate) screen_surface: Option<&'a TexRef>,
    pub(crate) text: &'a mut TextComposer,
    pub(crate) acc: &'a mut Accum,
    pub(crate) reads: &'a PlanReads,
    pub(crate) dedup: &'a mut BTreeMap<SnapshotDedupKey, Rc<TexRef>>,
    pub(crate) tuning: crate::core::RenderTuning,
}

pub(crate) fn apply_copy(input: CopyInput<'_, '_>, pass_target: &LayerId, copy: &CopyOp) -> Result<(), String> {
    let CopyInput {
        ctx,
        frame,
        layers,
        textures,
        gpu,
        pipelines,
        targets,
        surfaces,
        contents,
        bases,
        writes,
        backbuffer,
        backbuffer_gpu,
        screen_surface,
        text,
        acc,
        reads,
        dedup,
        tuning,
    } = input;
    if &copy.dest != pass_target {
        return Err("gfx.copy.target.mismatch".to_string());
    }
    if targets.has_snapshot(copy.id) {
        return Ok(());
    }
    let layer_source = match &copy.source {
        CopySource::Layer(id) if !copy.has_frozen_empty_source() => Some(id),
        _ => None,
    };
    if let Some(id) = layer_source {
        let current_content = contents.contains_key(id) && contents.base_matches(id, copy.source_texture.as_ref());
        if layers.contains_key(id) || !current_content {
            let token = base_token(frame, targets, layers, id, copy.source_texture.as_ref());
            if surfaces.sync_base(id, token) {
                contents.remove(id);
            }
        }
    }

    let screen_source = copy.source.is_screen();
    let source = match &copy.source {
        CopySource::Layer(id) if copy.has_frozen_empty_source() => {
            let tex = resolve_ref(
                ctx,
                textures,
                gpu,
                targets,
                id,
                &TextureRef::SolidBlack1x1,
                None,
                SOLID_EMPTY,
                bases,
            )?;
            Content::identity(tex, 0)
        }
        CopySource::Layer(id) => {
            let content = match resolve_source(
                &mut SourceContext {
                    ctx,
                    frame,
                    layers,
                    textures: &mut *textures,
                    gpu: &mut *gpu,
                    targets: &*targets,
                    surfaces: &*surfaces,
                    contents: &*contents,
                    bases: &mut *bases,
                },
                id,
                copy.source_texture.as_ref(),
                copy.seq,
                "gfx.copy.source.gone",
            ) {
                Err(reason)
                    if copy.blank_if_source_missing
                        && copy.texts.is_empty()
                        && matches!(copy.source_texture, Some(TextureRef::Asset(_)))
                        && reason == crate::core::texture::code::MISSING =>
                {
                    let tex = resolve_ref(
                        ctx,
                        textures,
                        gpu,
                        targets,
                        id,
                        &TextureRef::SolidBlack1x1,
                        None,
                        SOLID_EMPTY,
                        bases,
                    )?;
                    Content::identity(tex, 0)
                }
                result => result?,
            };
            if copy.texts.is_empty() {
                content
            } else {
                let raw = surfaces.raw_content(id).unwrap_or_else(|| content.clone());
                let (cpu, _info) = content_cpu(ctx, layers, textures, contents, id, &raw)?;
                let refs: Vec<&yu_gfx::TextDraw> = copy.texts.iter().collect();
                let images = text_images_for_draws(textures, &refs);
                let (composed, stats) = text.compose_layer_assets(&cpu, &copy.texts, None, &images);
                merge_text_stats(acc, stats);
                match composed {
                    Some(composed) => {
                        let id_upload = gpu
                            .upload(ctx, composed.width, composed.height, &composed.rgba, "copy text source")
                            .map_err(|diag| diag.code.to_string())?;
                        let uploaded = gpu.get(id_upload).ok_or_else(|| "gpu.upload_missing".to_string())?;
                        let tex = Rc::new(TexRef {
                            id: id_upload,
                            width: uploaded.width,
                            height: uploaded.height,
                            texture: uploaded.texture.clone(),
                            view: uploaded.view.clone(),
                        });

                        gpu.remove(id_upload, pipelines);
                        Content {
                            tex,
                            uv: [0.0, 0.0, 1.0, 1.0],
                            width: composed.width,
                            height: composed.height,
                            bilinear: false,
                            display: None,
                            hash: 0,
                        }
                    }
                    None => raw,
                }
            }
        }

        CopySource::Screen(_) => {
            if let Some(snapshot) = frame.screen_snapshots.get(&copy.id) {
                Content::identity(
                    screen_snapshot_content(
                        &mut CopyInput {
                            ctx,
                            frame,
                            layers,
                            textures: &mut *textures,
                            gpu: &mut *gpu,
                            pipelines: &mut *pipelines,
                            targets: &mut *targets,
                            surfaces: &mut *surfaces,
                            contents: &mut *contents,
                            bases: &mut *bases,
                            writes: &mut *writes,
                            backbuffer,
                            backbuffer_gpu: &mut *backbuffer_gpu,
                            screen_surface,
                            text: &mut *text,
                            acc: &mut *acc,
                            reads,
                            dedup: &mut *dedup,
                            tuning,
                        },
                        snapshot,
                        copy.id,
                    )?,
                    0,
                )
            } else if let Some(screen) = screen_surface {
                Content::identity(Rc::new(screen.clone()), 0)
            } else {
                backbuffer_content(ctx, frame, gpu, pipelines, backbuffer, backbuffer_gpu, writes)?
            }
        }
        CopySource::Group(group) => {
            let pass = frame
                .passes
                .iter()
                .find(|pass| matches!(&pass.target, PassTarget::Offscreen(target) if target == group))
                .ok_or_else(|| "gfx.copy.source.offscreen_missing".to_string())?;
            let (width, height) = group_surface_size(frame, group);
            if width == 0 || height == 0 {
                return Err("group.size.zero".to_string());
            }
            let tex = surfaces.acquire(ctx, width, height, "frozen group")?;
            let group_layers = frame.layers.iter().map(|layer| (&layer.id, layer.as_ref())).collect();
            compose_copy_pass(
                CopyPassInput {
                    ctx,
                    frame,
                    textures: &mut *textures,
                    gpu: &mut *gpu,
                    pipelines: &mut *pipelines,
                    targets: &mut *targets,
                    layers: &group_layers,
                    contents: &*contents,
                    bases: &mut *bases,
                    writes: &mut *writes,
                },
                &tex,
                &pass.ops,
                pass.clear.unwrap_or(Clear::explicit([0, 0, 0, 0])),
            )?;
            Content::identity(tex, 0)
        }
    };
    let (sw, sh) = (source.width, source.height);
    let (x0, y0, x1, y1) = copy.region.resolve(sw, sh);
    let (out_w, out_h) = copy
        .output_size(sw, sh)
        .ok_or_else(|| "gfx.copy.region.too_large".to_string())?;
    let full = x0 == 0 && y0 == 0 && x1 == i64::from(sw) - 1 && y1 == i64::from(sh) - 1;
    let clip_x0 = x0.clamp(0, i64::from(sw));
    let clip_y0 = y0.clamp(0, i64::from(sh));
    let clip_w = (x1.clamp(-1, i64::from(sw) - 1) + 1 - clip_x0).max(0) as u32;
    let clip_h = (y1.clamp(-1, i64::from(sh) - 1) + 1 - clip_y0).max(0) as u32;
    let snapshot = DeferredSnapshot {
        dest: copy.dest.clone(),
        source: source.clone(),
        out_w,
        out_h,
        clip_x0,
        clip_y0,
        clip_w,
        clip_h,
    };

    let reusable = !screen_source && !targets.is_offscreen_texture(source.tex.id);
    let dedup_key = (copy.texts.is_empty() && reusable).then(|| SnapshotDedupKey {
        source_tex: source.tex.id,
        source_hash: source.hash,
        x0,
        y0,
        x1,
        y1,
        out_w,
        out_h,
        full,
    });

    let may_defer =
        copy.texts.is_empty() && reusable && !reads.snapshots.contains(&copy.id) && !reads.layers.contains(&copy.dest);
    let frozen_screen = screen_source && frame.screen_snapshots.contains_key(&copy.id);
    let tex = if (reusable || frozen_screen) && full && source.is_identity() && out_w == sw && out_h == sh {
        surfaces.note_alias_hit();
        source.tex.clone()
    } else if let Some(hit) = dedup_key.as_ref().and_then(|key| dedup.get(key).cloned()) {
        surfaces.note_alias_hit();
        surfaces.stats_mut().snapshot_deduped += 1;
        hit
    } else if targets.defer_enabled() && may_defer {
        targets.defer_snapshot(copy.id, snapshot);
        surfaces.stats_mut().snapshots_deferred += 1;
        return Ok(());
    } else {
        let tex = materialize_snapshot_copy(ctx, pipelines, surfaces, writes, &snapshot)?;
        if let Some(key) = dedup_key {
            dedup.insert(key, tex.clone());
        }
        tex
    };
    targets.set_snapshot(copy.id, tex.clone());
    let content = snapshot_content(copy.id, tex);

    let dest_holds = layers
        .get(&copy.dest)
        .is_none_or(|layer| matches!(&layer.texture, TextureRef::Snapshot(sid) if *sid == copy.id));
    if dest_holds {
        contents.insert(copy.dest.clone(), content.clone());
        contents.set_base(&copy.dest, TextureRef::Snapshot(copy.id));
        surfaces.set_content(&copy.dest, content);
    }
    Ok(())
}
