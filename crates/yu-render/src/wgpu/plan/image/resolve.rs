use std::collections::BTreeMap;
use std::collections::HashMap;
use std::rc::Rc;

use yu_diag::Diag;
use yu_gfx::CompositorFrame;
use yu_gfx::ImageTargetBase;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::TextureRef;

use crate::core::SOLID_EMPTY;
use crate::core::TextureStore;
use crate::core::report::code_diag;
use crate::wgpu::device::GpuContext;
use crate::wgpu::plan::base_token;
use crate::wgpu::plan::fnv_bytes;
use crate::wgpu::plan::fnv_mix;
use crate::wgpu::plan::resolve_ref;
use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;
pub(crate) struct SourceContext<'a> {
    pub(crate) ctx: &'a GpuContext,
    pub(crate) frame: &'a CompositorFrame,
    pub(crate) layers: &'a HashMap<&'a LayerId, &'a Layer>,
    pub(crate) textures: &'a mut TextureStore,
    pub(crate) gpu: &'a mut TextureCache,
    pub(crate) targets: &'a TargetSet,
    pub(crate) surfaces: &'a LayerSurfaces,
    pub(crate) contents: &'a Contents,
    pub(crate) bases: &'a mut BTreeMap<(LayerId, u64), Rc<TexRef>>,
}

pub(crate) fn resolve_target_base(
    env: &mut SourceContext<'_>,
    id: &LayerId,
    fallback: Option<&TextureRef>,
    recorded: Option<&ImageTargetBase>,
    solid_size: Option<(u32, u32)>,
) -> Result<Content, Diag> {
    let SourceContext {
        ctx,
        frame,
        layers,
        textures,
        gpu,
        targets,
        bases,
        ..
    } = env;
    let layer = layers.get(id).copied().or_else(|| {
        frame
            .screen_snapshots
            .values()
            .rev()
            .find_map(|snapshot| snapshot.layers.iter().find(|layer| &layer.id == id))
            .map(AsRef::as_ref)
    });
    if let Some(layer) = layer
        && layer.is_group()
    {
        return Err(code_diag("gfx.imageop.target.group"));
    }

    let recorded_texture = if layer.is_none() {
        recorded.map(|base| &base.texture)
    } else {
        None
    };
    let live = layer
        .map(|layer| &layer.texture)
        .filter(|texture| !matches!(texture, TextureRef::None));
    let texture = if let Some(recorded_texture) = recorded_texture {
        recorded_texture
    } else {
        match (live, fallback) {
            (Some(live), Some(fallback)) if *live != *fallback => fallback,
            (Some(live), _) => live,
            (None, Some(fallback)) => fallback,
            (None, None) => {
                return Err(if layer.is_some() {
                    code_diag("gfx.imageop.texture.none")
                } else {
                    code_diag("gfx.imageop.target.unsupported")
                });
            }
        }
    };
    let fill = if layer.is_some() {
        layer.and_then(|layer| layer.fill)
    } else {
        recorded.and_then(|base| base.fill)
    };
    let explicit_size = solid_size.or_else(|| {
        if layer.is_some() {
            layer
                .and_then(|layer| layer.image_size())
                .map(|size| (size.width, size.height))
        } else {
            recorded
                .and_then(|base| base.size)
                .map(|size| (size.width, size.height))
        }
    });
    match texture {
        TextureRef::Snapshot(copy_id) if targets.snapshot(*copy_id).is_none() => {
            if let Some(content) = targets.snapshot_content(*copy_id) {
                return Ok(content.clone());
            }
            Err(code_diag("gfx.imageop.copy_source.unsupported"))
        }
        texture => {
            let tex = resolve_ref(ctx, textures, gpu, targets, id, texture, fill, SOLID_EMPTY, bases)?;

            let (width, height) = match texture {
                TextureRef::SolidBlack1x1 => explicit_size.unwrap_or((tex.width, tex.height)),
                _ => (tex.width, tex.height),
            };
            let mut hash = 0xcbf2_9ce4_8422_2325u64;
            fnv_bytes(&mut hash, id.as_bytes());
            fnv_mix(&mut hash, tex.id);
            fnv_mix(&mut hash, u64::from(width) << 32 | u64::from(height));
            Ok(Content {
                tex,
                uv: [0.0, 0.0, 1.0, 1.0],
                width,
                height,
                bilinear: false,
                display: None,
                hash,
            })
        }
    }
}

pub(crate) fn resolve_source(
    env: &mut SourceContext<'_>,
    id: &LayerId,
    fallback: Option<&TextureRef>,
    consumer_seq: u64,
    missing: &'static str,
) -> Result<Content, Diag> {
    let SourceContext {
        ctx,
        frame,
        layers,
        textures,
        gpu,
        targets,
        surfaces,
        contents,
        bases,
    } = env;
    let layer = layers.get(id).copied();

    let replaced = match (layer, fallback) {
        (Some(layer), Some(fallback)) => layer.texture != *fallback,
        _ => false,
    };

    let replayed_snapshot = matches!(fallback, Some(TextureRef::Snapshot(_)));
    if (!replaced || replayed_snapshot) && contents.base_matches(id, fallback) {
        if let Some(content) = contents.get(id) {
            return Ok(content.clone());
        }

        let base = base_token(frame, targets, layers, id, fallback);
        if let Some(content) = surfaces.applied_content_before(id, base, consumer_seq) {
            return Ok(content.clone());
        }
    }
    let texture = match (layer, fallback) {
        (Some(layer), Some(fallback)) if !layer.is_group() && layer.texture != *fallback => fallback,
        (Some(layer), _) if !layer.is_group() => &layer.texture,
        (Some(_), _) => return Err(code_diag("gfx.copy.source.group_unsupported")),
        (None, Some(fallback)) => fallback,
        (None, None) => return Err(code_diag(missing)),
    };
    if let TextureRef::Snapshot(copy_id) = texture
        && let Some(content) = targets.snapshot_content(*copy_id)
    {
        return Ok(content.clone());
    }
    let tex = resolve_ref(
        ctx,
        textures,
        gpu,
        targets,
        id,
        texture,
        layer.and_then(|layer| layer.fill),
        SOLID_EMPTY,
        bases,
    )?;
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    fnv_bytes(&mut hash, id.as_bytes());
    fnv_mix(&mut hash, tex.id);

    let (width, height) = match texture {
        TextureRef::SolidBlack1x1 => layer
            .and_then(|layer| layer.image_size())
            .map(|size| (size.width, size.height))
            .unwrap_or((tex.width, tex.height)),
        _ => (tex.width, tex.height),
    };
    Ok(Content {
        tex,
        uv: [0.0, 0.0, 1.0, 1.0],
        width,
        height,
        bilinear: false,
        display: None,
        hash,
    })
}
