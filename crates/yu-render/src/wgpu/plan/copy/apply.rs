use std::collections::BTreeMap;
use std::collections::HashMap;
use std::rc::Rc;

use yu_diag::Diag;
use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyOp;
use yu_gfx::CopySource;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::PassTarget;
use yu_gfx::TextureRef;
use yu_gfx::error::code;

use crate::core::SOLID_EMPTY;
use crate::core::Surface;
use crate::core::TextComposer;
use crate::core::TextureStore;
use crate::core::report::code_diag;
use crate::wgpu::device::GpuContext;
use crate::wgpu::passes::Accum;
use crate::wgpu::passes::SurfaceWrites;
use crate::wgpu::passes::group_surface_size;
use crate::wgpu::passes::merge_text_stats;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::plan::PlanReads;
use crate::wgpu::plan::ResolveRefRequest;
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

impl<'a, 'w> CopyInput<'a, 'w> {
    fn reborrow<'s>(&'s mut self) -> CopyInput<'s, 'w>
    where
        'w: 's,
    {
        CopyInput {
            ctx: self.ctx,
            frame: self.frame,
            layers: self.layers,
            textures: &mut *self.textures,
            gpu: &mut *self.gpu,
            pipelines: &mut *self.pipelines,
            targets: &mut *self.targets,
            surfaces: &mut *self.surfaces,
            contents: &mut *self.contents,
            bases: &mut *self.bases,
            writes: self.writes,
            backbuffer: self.backbuffer,
            backbuffer_gpu: &mut *self.backbuffer_gpu,
            screen_surface: self.screen_surface,
            text: &mut *self.text,
            acc: &mut *self.acc,
            reads: self.reads,
            dedup: &mut *self.dedup,
            tuning: self.tuning,
        }
    }
}

pub(crate) fn apply_copy(input: CopyInput<'_, '_>, pass_target: &LayerId, copy: &CopyOp) -> Result<(), Diag> {
    let mut input = input;
    if &copy.dest != pass_target {
        return Err(code_diag("gfx.copy.target.mismatch"));
    }
    if input.targets.has_snapshot(copy.id) {
        return Ok(());
    }
    sync_layer_source_base(&mut input, copy);

    let screen_source = copy.source.is_screen();
    let source = resolve_copy_source(&mut input, copy)?;
    let (sw, sh) = (source.width, source.height);
    let (x0, y0, x1, y1) = copy.region.resolve(sw, sh);
    let (out_w, out_h) = copy
        .output_size(sw, sh)
        .ok_or_else(|| code_diag("gfx.copy.region.too_large"))?;
    let full = x0 == 0 && y0 == 0 && x1 == i64::from(sw) - 1 && y1 == i64::from(sh) - 1;
    let clip_x0 = x0.clamp(0, i64::from(sw));
    let clip_y0 = y0.clamp(0, i64::from(sh));
    let clip_w = (x1.clamp(-1, i64::from(sw) - 1) + 1 - clip_x0).max(0) as u32;
    let clip_h = (y1.clamp(-1, i64::from(sh) - 1) + 1 - clip_y0).max(0) as u32;
    let snapshot = DeferredSnapshot {
        dest: copy.dest.clone(),
        source,
        out_w,
        out_h,
        clip_x0,
        clip_y0,
        clip_w,
        clip_h,
    };

    let reusable = !screen_source && !input.targets.is_offscreen_texture(snapshot.source.tex.id);
    let dedup_key = (copy.texts.is_empty() && reusable).then(|| SnapshotDedupKey {
        source_tex: snapshot.source.tex.id,
        source_hash: snapshot.source.hash,
        x0,
        y0,
        x1,
        y1,
        out_w,
        out_h,
        full,
    });
    let may_defer = copy.texts.is_empty()
        && reusable
        && !input.reads.snapshots.contains(&copy.id)
        && !input.reads.layers.contains(&copy.dest);
    let frozen_screen = screen_source && input.frame.screen_snapshots.contains_key(&copy.id);

    let tex = if (reusable || frozen_screen) && full && snapshot.source.is_identity() && out_w == sw && out_h == sh {
        input.surfaces.note_alias_hit();
        snapshot.source.tex.clone()
    } else if let Some(hit) = dedup_key.as_ref().and_then(|key| input.dedup.get(key).cloned()) {
        input.surfaces.note_alias_hit();
        input.surfaces.stats_mut().snapshot_deduped += 1;
        hit
    } else if input.targets.defer_enabled() && may_defer {
        input.targets.defer_snapshot(copy.id, snapshot);
        input.surfaces.stats_mut().snapshots_deferred += 1;
        return Ok(());
    } else {
        let tex = materialize_snapshot_copy(input.ctx, input.pipelines, input.surfaces, input.writes, &snapshot)?;
        if let Some(key) = dedup_key {
            input.dedup.insert(key, tex.clone());
        }
        tex
    };
    input.targets.set_snapshot(copy.id, tex.clone());
    let content = snapshot_content(copy.id, tex);

    let dest_holds = input
        .layers
        .get(&copy.dest)
        .is_none_or(|layer| matches!(&layer.texture, TextureRef::Snapshot(sid) if *sid == copy.id));
    if dest_holds {
        input.contents.insert(copy.dest.clone(), content.clone());
        input.contents.set_base(&copy.dest, TextureRef::Snapshot(copy.id));
        input.surfaces.set_content(&copy.dest, content);
    }
    Ok(())
}

fn sync_layer_source_base(input: &mut CopyInput<'_, '_>, copy: &CopyOp) {
    let CopySource::Layer(id) = &copy.source else {
        return;
    };
    if copy.has_frozen_empty_source() {
        return;
    }
    let current_content =
        input.contents.contains_key(id) && input.contents.base_matches(id, copy.source_texture.as_ref());
    if input.layers.contains_key(id) || !current_content {
        let token = base_token(
            input.frame,
            input.targets,
            input.layers,
            id,
            copy.source_texture.as_ref(),
        );
        if input.surfaces.sync_base(id, token) {
            input.contents.remove(id);
        }
    }
}

fn empty_layer_source(
    ctx: &GpuContext,
    textures: &mut TextureStore,
    gpu: &mut TextureCache,
    targets: &TargetSet,
    id: &LayerId,
    bases: &mut BTreeMap<(LayerId, u64), Rc<TexRef>>,
) -> Result<Content, Diag> {
    let tex = resolve_ref(
        ctx,
        textures,
        gpu,
        targets,
        ResolveRefRequest {
            id,
            texture: &TextureRef::SolidBlack1x1,
            fill: None,
            blank: SOLID_EMPTY,
        },
        bases,
    )?;
    Ok(Content::identity(tex, 0))
}

fn resolve_layer_copy_content(input: &mut CopyInput<'_, '_>, id: &LayerId, copy: &CopyOp) -> Result<Content, Diag> {
    let content = match resolve_source(
        &mut SourceContext {
            ctx: input.ctx,
            frame: input.frame,
            layers: input.layers,
            textures: &mut *input.textures,
            gpu: &mut *input.gpu,
            targets: &*input.targets,
            surfaces: &*input.surfaces,
            contents: &*input.contents,
            bases: &mut *input.bases,
        },
        id,
        copy.source_texture.as_ref(),
        copy.seq,
        code::COPY_SOURCE_GONE,
    ) {
        Err(reason)
            if copy.blank_if_source_missing
                && copy.texts.is_empty()
                && matches!(copy.source_texture, Some(TextureRef::Asset(_)))
                && reason.code == crate::core::texture::code::MISSING =>
        {
            empty_layer_source(input.ctx, input.textures, input.gpu, input.targets, id, input.bases)?
        }
        result => result?,
    };
    if copy.texts.is_empty() {
        return Ok(content);
    }
    let raw = input.surfaces.raw_content(id).unwrap_or_else(|| content.clone());
    let (cpu, _info) = content_cpu(input.ctx, input.layers, input.textures, input.contents, id, &raw)?;
    let refs: Vec<&yu_gfx::TextDraw> = copy.texts.iter().collect();
    let images = text_images_for_draws(input.textures, &refs);
    let (composed, stats) = input.text.compose_layer_assets(&cpu, &copy.texts, None, &images);
    merge_text_stats(input.acc, stats);
    match composed {
        Some(composed) => {
            let id_upload = input.gpu.upload(
                input.ctx,
                composed.width,
                composed.height,
                &composed.rgba,
                "copy text source",
            )?;
            let uploaded = input
                .gpu
                .get(id_upload)
                .ok_or_else(|| code_diag("gpu.upload_missing"))?;
            let tex = Rc::new(TexRef {
                id: id_upload,
                width: uploaded.width,
                height: uploaded.height,
                texture: uploaded.texture.clone(),
                view: uploaded.view.clone(),
            });
            input.gpu.remove(id_upload, input.pipelines);
            Ok(Content {
                tex,
                uv: [0.0, 0.0, 1.0, 1.0],
                width: composed.width,
                height: composed.height,
                bilinear: false,
                display: None,
                hash: 0,
            })
        }
        None => Ok(raw),
    }
}

fn resolve_copy_source(input: &mut CopyInput<'_, '_>, copy: &CopyOp) -> Result<Content, Diag> {
    match &copy.source {
        CopySource::Layer(id) if copy.has_frozen_empty_source() => {
            empty_layer_source(input.ctx, input.textures, input.gpu, input.targets, id, input.bases)
        }
        CopySource::Layer(id) => resolve_layer_copy_content(input, id, copy),
        CopySource::Screen(_) => {
            if let Some(snapshot) = input.frame.screen_snapshots.get(&copy.id) {
                let mut reborrowed = input.reborrow();
                Ok(Content::identity(
                    screen_snapshot_content(&mut reborrowed, snapshot, copy.id)?,
                    0,
                ))
            } else if let Some(screen) = input.screen_surface {
                Ok(Content::identity(Rc::new(screen.clone()), 0))
            } else {
                backbuffer_content(
                    input.ctx,
                    input.frame,
                    input.gpu,
                    input.pipelines,
                    input.backbuffer,
                    input.backbuffer_gpu,
                    input.writes,
                )
            }
        }
        CopySource::Group(group) => {
            let pass = input
                .frame
                .passes
                .iter()
                .find(|pass| matches!(&pass.target, PassTarget::Offscreen(target) if target == group))
                .ok_or_else(|| code_diag("gfx.copy.source.offscreen_missing"))?;
            let (width, height) = group_surface_size(input.frame, group);
            if width == 0 || height == 0 {
                return Err(code_diag("group.size.zero"));
            }
            let tex = input.surfaces.acquire(input.ctx, width, height, "frozen group")?;
            let group_layers = input
                .frame
                .layers
                .iter()
                .map(|layer| (&layer.id, layer.as_ref()))
                .collect();
            compose_copy_pass(
                CopyPassInput {
                    ctx: input.ctx,
                    frame: input.frame,
                    textures: &mut *input.textures,
                    gpu: &mut *input.gpu,
                    pipelines: &mut *input.pipelines,
                    targets: &mut *input.targets,
                    layers: &group_layers,
                    contents: &*input.contents,
                    bases: &mut *input.bases,
                    writes: &mut *input.writes,
                },
                &tex,
                &pass.ops,
                pass.clear.unwrap_or(Clear::explicit([0, 0, 0, 0])),
            )?;
            Ok(Content::identity(tex, 0))
        }
    }
}
