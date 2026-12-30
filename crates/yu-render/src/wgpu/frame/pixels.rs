use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::rc::Rc;

use yu_diag::Diag;
use yu_gfx::CompositorFrame;
use yu_gfx::ImageOp;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::TextureRef;
use yu_gfx::error::code;

use crate::core::TextComposer;
use crate::core::TextureStore;
use crate::core::report::code_diag;
use crate::wgpu::device::GpuContext;
use crate::wgpu::frame::TextUploads;
use crate::wgpu::frame::base_token;
use crate::wgpu::frame::image::resolve_source;
use crate::wgpu::frame::merge::MergePatches;
use crate::wgpu::frame::passes::Accum;
use crate::wgpu::frame::passes::SurfaceWrites;
use crate::wgpu::frame::text::image_signature;
use crate::wgpu::frame::text::source_with_texts;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;

pub(crate) struct ImageApplyInput<'a, 'w> {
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
    pub(crate) text: &'a mut TextComposer,
    pub(crate) source_text_uploads: &'a mut TextUploads,
    pub(crate) acc: &'a mut Accum,
    pub(crate) writes: &'a mut SurfaceWrites<'w>,
    pub(crate) merge_patches: &'a mut MergePatches,
    pub(crate) chain_index: &'a mut BTreeMap<LayerId, usize>,
    pub(crate) dead_writes: &'a BTreeSet<(LayerId, u64)>,
}

pub(crate) fn apply_image(
    input: ImageApplyInput<'_, '_>,
    pass_target: &LayerId,
    force_materialize: bool,
    image: &ImageOp,
) -> Result<(), Diag> {
    let ImageApplyInput {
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
        text,
        source_text_uploads,
        acc,
        writes,
        merge_patches,
        chain_index,
        dead_writes,
    } = input;
    let target = image.target.as_ref().unwrap_or(&image.source);
    if target != pass_target {
        return Err(code_diag("gfx.imageop.target.mismatch"));
    }

    let target_fallback = if target == &image.source {
        image.source_texture.as_ref()
    } else if layers.contains_key(target) {
        None
    } else {
        image.target_base.as_ref().map(|base| &base.texture)
    };
    let token = base_token(targets, layers, target, target_fallback);
    if surfaces.sync_base(target, token) {
        contents.remove(target);
        chain_index.insert(target.clone(), 0);
    }

    {
        let mut sync = |id: &LayerId, fallback: Option<&TextureRef>| {
            let token = base_token(targets, layers, id, fallback);
            if surfaces.sync_base(id, token) {
                contents.remove(id);
                chain_index.insert(id.clone(), 0);
            }
        };
        sync(&image.source, image.source_texture.as_ref());
        if let Some(source2) = &image.source2 {
            sync(source2, None);
        }
        if let Some(source3) = &image.source3 {
            sync(source3, None);
        }
    }
    let source = resolve_source(
        &mut crate::wgpu::frame::image::SourceContext {
            ctx,
            frame,
            layers,
            textures: &mut *textures,
            gpu: &mut *gpu,
            targets,
            surfaces: &*surfaces,
            contents: &*contents,
            bases: &mut *bases,
        },
        &image.source,
        image.source_texture.as_ref(),
        image.seq,
        if image.action.is_scale() {
            "gfx.copy.source.missing"
        } else {
            code::COPY_SOURCE_GONE
        },
    )?;
    let source = if image.texts.is_empty() {
        source
    } else {
        source_with_texts(
            crate::wgpu::frame::text::TextSourceInput {
                ctx,
                layers,
                textures: &mut *textures,
                gpu: &mut *gpu,
                pipelines: &mut *pipelines,
                targets,
                surfaces: &*surfaces,
                contents: &*contents,
                text: &mut *text,
                uploads: &mut *source_text_uploads,
                acc: &mut *acc,
            },
            &image.source,
            image.source_texture.as_ref(),
            source,
            &image.texts,
            image.texts_signature,
        )?
    };
    let source2 = match &image.source2 {
        Some(id) => Some(resolve_source(
            &mut crate::wgpu::frame::image::SourceContext {
                ctx,
                frame,
                layers,
                textures: &mut *textures,
                gpu: &mut *gpu,
                targets,
                surfaces: &*surfaces,
                contents: &*contents,
                bases: &mut *bases,
            },
            id,
            None,
            image.seq,
            code::COPY_SOURCE_GONE,
        )?),
        None => None,
    };
    let source3 = match &image.source3 {
        Some(id) => Some(resolve_source(
            &mut crate::wgpu::frame::image::SourceContext {
                ctx,
                frame,
                layers,
                textures: &mut *textures,
                gpu: &mut *gpu,
                targets,
                surfaces: &*surfaces,
                contents: &*contents,
                bases: &mut *bases,
            },
            id,
            None,
            image.seq,
            code::COPY_SOURCE_GONE,
        )?),
        None => None,
    };

    let source_hash = if &image.source == target { token } else { source.hash };
    let source2_hash = match &image.source2 {
        Some(id) if id == target => token,
        _ => source2.as_ref().map_or(0, |content| content.hash),
    };
    let source3_hash = match &image.source3 {
        Some(id) if id == target => token,
        _ => source3.as_ref().map_or(0, |content| content.hash),
    };
    let signature = image_signature(image, source_hash, source2_hash, source3_hash);
    let index = *chain_index.entry(target.clone()).or_insert(0);

    if !force_materialize
        && surfaces
            .applied_at(target, index)
            .is_some_and(|(seq, sig)| seq == image.seq && sig == signature)
    {
        *chain_index.get_mut(target).expect("inserted above") += 1;
        surfaces.note_reused_layer();
        return Ok(());
    }

    if !force_materialize && dead_writes.contains(&(target.clone(), image.seq)) {
        if surfaces.applied_len(target) > index {
            surfaces.truncate_applied(target, index);
        }
        surfaces.push_applied(target, (image.seq, signature));
        *chain_index.get_mut(target).expect("inserted above") += 1;
        surfaces.stats_mut().dead_writes += 1;
        return Ok(());
    }
    if surfaces.applied_len(target) > index {
        surfaces.truncate_applied(target, 0);
        surfaces.clear_content(target);
        contents.remove(target);
        *chain_index.get_mut(target).expect("inserted above") = 0;
    }
    crate::wgpu::frame::pixel_op::apply_image_pixels(
        &mut crate::wgpu::frame::pixel_op::PixelOpEnv {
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
            merge_patches: &mut *merge_patches,
        },
        target,
        image,
        source,
        source2,
        source3,
    )?;

    surfaces.push_applied(target, (image.seq, signature));
    *chain_index.get_mut(target).expect("inserted above") += 1;
    Ok(())
}
