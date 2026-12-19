use std::collections::HashMap;
use std::rc::Rc;

use yu_diag::Diag;
use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::TextureRef;

use crate::core::SOLID_EMPTY;
use crate::core::TextComposer;
use crate::core::Texture;
use crate::core::TextureStore;
use crate::core::report::code_diag;
use crate::core::text::LayerComposeInput;
use crate::wgpu::device::GpuContext;
use crate::wgpu::passes::Accum;
use crate::wgpu::passes::merge_text_stats;
use crate::wgpu::passes::note_text_diag;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::plan::CpuBaseInfo;
use crate::wgpu::plan::SOURCE_TEXT_SUFFIX;
use crate::wgpu::plan::TextUploads;
use crate::wgpu::plan::base_token;
use crate::wgpu::plan::fnv_mix;
use crate::wgpu::plan::text::content_cpu;
use crate::wgpu::plan::text::signature::text_images_for_draws;
use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;

pub(crate) struct TextSourceInput<'a> {
    pub(crate) ctx: &'a GpuContext,
    pub(crate) frame: &'a CompositorFrame,
    pub(crate) layers: &'a HashMap<&'a LayerId, &'a Layer>,
    pub(crate) textures: &'a mut TextureStore,
    pub(crate) gpu: &'a mut TextureCache,
    pub(crate) pipelines: &'a mut PipelineCache,
    pub(crate) targets: &'a TargetSet,
    pub(crate) surfaces: &'a LayerSurfaces,
    pub(crate) contents: &'a Contents,
    pub(crate) text: &'a mut TextComposer,
    pub(crate) uploads: &'a mut TextUploads,
    pub(crate) acc: &'a mut Accum,
}

pub(crate) fn source_with_texts(
    input: TextSourceInput<'_>,
    id: &LayerId,
    fallback: Option<&TextureRef>,
    source: Content,
    texts: &[yu_gfx::TextDraw],
    signature: u64,
) -> Result<Content, Diag> {
    let TextSourceInput {
        ctx,
        frame,
        layers,
        textures,
        gpu,
        pipelines,
        targets,
        surfaces,
        contents,
        text,
        uploads,
        acc,
    } = input;
    let dims = (source.width, source.height);
    if dims.0 == 0 || dims.1 == 0 {
        note_text_diag(acc, "text.layer_base: text.layer_size_unknown".to_string());
        return Ok(source);
    }
    let key = LayerId::new([id.as_bytes(), SOURCE_TEXT_SUFFIX].concat());
    let mut base_key = base_token(frame, targets, layers, id, fallback);
    fnv_mix(&mut base_key, surfaces.raw_identity(id).unwrap_or(source.hash));
    let refs: Vec<&yu_gfx::TextDraw> = texts.iter().collect();
    let images = text_images_for_draws(textures, &refs);
    let composed = text.compose_layer_cached_assets(
        &key,
        signature,
        LayerComposeInput {
            base_key,
            base_dims: dims,
            draws: &refs,
            layout: None,
        },
        &images,
        || {
            source_text_cpu_base(ctx, layers, textures, contents, id, fallback, &source)
                .map(|(texture, _)| Rc::new(texture))
        },
    );
    let (composed, stats) = match composed {
        Ok(value) => value,
        Err(reason) => {
            note_text_diag(acc, format!("text.layer_base: {reason}"));
            return Ok(source);
        }
    };
    merge_text_stats(acc, stats);
    let Some(composed) = composed else {
        return Ok(source);
    };
    let cached = uploads.layers.get(&key).map(|(hash, tex)| (*hash, Rc::clone(tex)));
    let reused = cached.as_ref().is_some_and(|(hash, tex)| {
        *hash == composed.hash && tex.width == composed.texture.width && tex.height == composed.texture.height
    });
    let tex = if reused {
        cached.expect("reused checked above").1
    } else {
        if let Some((_, old_tex)) = cached {
            gpu.remove(old_tex.id, pipelines);
        }
        let id_upload = gpu.upload(
            ctx,
            composed.texture.width,
            composed.texture.height,
            &composed.texture.rgba,
            "cgact source text",
        )?;
        let uploaded = gpu.get(id_upload).ok_or_else(|| code_diag("gpu.upload_missing"))?;
        Rc::new(TexRef {
            id: id_upload,
            width: uploaded.width,
            height: uploaded.height,
            texture: uploaded.texture.clone(),
            view: uploaded.view.clone(),
        })
    };
    uploads.layers.insert(key, (composed.hash, Rc::clone(&tex)));
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    fnv_mix(&mut hash, source.hash);
    fnv_mix(&mut hash, signature);
    fnv_mix(&mut hash, composed.hash);
    Ok(Content {
        tex,
        uv: [0.0, 0.0, 1.0, 1.0],
        width: dims.0,
        height: dims.1,
        bilinear: source.bilinear,
        display: source.display,
        hash,
    })
}

pub(crate) fn source_text_cpu_base(
    ctx: &GpuContext,
    layers: &HashMap<&LayerId, &Layer>,
    textures: &mut TextureStore,
    contents: &Contents,
    id: &LayerId,
    fallback: Option<&TextureRef>,
    source: &Content,
) -> Result<(Texture, CpuBaseInfo), Diag> {
    let layer = layers.get(id).copied();
    let replaced = matches!((layer, fallback), (Some(layer), Some(fallback)) if layer.texture != *fallback);
    if !replaced
        && !contents.contains_key(id)
        && source.uv == [0.0, 0.0, 1.0, 1.0]
        && let Some(layer) = layer
        && matches!(layer.texture, TextureRef::SolidBlack1x1)
    {
        let px = layer.fill.unwrap_or(SOLID_EMPTY);
        return Ok((
            Texture {
                width: source.width,
                height: source.height,
                rgba: px.repeat(source.width as usize * source.height as usize),
            },
            CpuBaseInfo::default(),
        ));
    }
    content_cpu(ctx, layers, textures, contents, id, source)
}
