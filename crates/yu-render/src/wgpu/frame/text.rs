mod layer;
mod layer_gpu;

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::rc::Rc;

use yu_diag::Diag;
use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::Pixels;
use yu_gfx::TextureRef;

use crate::core::SOLID_BLACK_PX;
use crate::core::TextComposer;
use crate::core::Texture;
use crate::core::TextureStore;
use crate::wgpu::device::GpuContext;
use crate::wgpu::frame::ResolveRefRequest;
use crate::wgpu::frame::TextUploads;
use crate::wgpu::frame::content_region;
use crate::wgpu::frame::fnv_bytes;
use crate::wgpu::frame::fnv_mix;
use crate::wgpu::frame::passes::Accum;
use crate::wgpu::frame::resolve_ref;
use crate::wgpu::frame::text::layer::apply_text_for_layer;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;

pub(crate) struct AssetBaseCaches<'p> {
    pub textures: &'p mut TextureStore,
    pub gpu: &'p mut TextureCache,
    pub targets: &'p TargetSet,
    pub bases: &'p mut BTreeMap<(LayerId, u64), Rc<TexRef>>,
}

impl TextUploads {
    pub(crate) fn clear(&mut self) -> Vec<u64> {
        let mut removed = Vec::new();
        removed.extend(self.layers.values().map(|(_, tex)| tex.id));
        self.layers.clear();
        removed
    }

    pub(crate) fn retain(&mut self, live: &rustc_hash::FxHashSet<&LayerId>) -> Vec<u64> {
        let mut removed = Vec::new();
        self.layers.retain(|id, (_, tex)| {
            if live.contains(id) {
                true
            } else {
                removed.push(tex.id);
                false
            }
        });
        removed
    }

    pub(crate) fn retain_derived(&mut self, live: &rustc_hash::FxHashSet<&LayerId>, suffix: &[u8]) -> Vec<u64> {
        let mut removed = Vec::new();
        self.layers
            .retain(|id, (_, tex)| match id.as_bytes().strip_suffix(suffix) {
                Some(source) if live.contains(&LayerId::new(source)) => true,
                Some(_) => {
                    removed.push(tex.id);
                    false
                }
                None => true,
            });
        removed
    }

    pub(crate) fn live_texture_ids(&self, out: &mut BTreeSet<u64>) {
        self.visit_textures(&mut |id, _| {
            out.insert(id);
        });
    }

    pub(crate) fn visit_textures(&self, visit: &mut impl FnMut(u64, usize)) {
        for (_, tex) in self.layers.values() {
            visit(tex.id, tex.bytes());
        }
    }

    pub(crate) fn holds_texture(&self, id: u64) -> bool {
        self.layers.values().any(|(_, tex)| tex.id == id)
    }

    pub(crate) fn live_bytes(&self) -> usize {
        self.layers.values().map(|(_, tex)| tex.bytes()).sum()
    }
}

pub(super) fn asset_identity_base(
    ctx: &GpuContext,
    layers: &HashMap<&LayerId, &Layer>,
    params: AssetBaseCaches<'_>,
    id: &LayerId,
    raw: &Content,
) -> Option<Pixels> {
    let AssetBaseCaches {
        textures,
        gpu,
        targets,
        bases,
    } = params;
    let layer = layers.get(id).copied()?;
    let TextureRef::Asset(key) = &layer.texture else {
        return None;
    };
    let tex = resolve_ref(
        ctx,
        textures,
        gpu,
        targets,
        ResolveRefRequest {
            id,
            texture: &layer.texture,
            fill: None,
            blank: SOLID_BLACK_PX,
        },
        bases,
    )
    .ok()?;
    if raw.tex.id != tex.id {
        return None;
    }
    let asset = textures.resolve_shared(key).ok()?;
    if raw.is_identity() {
        return Some(asset);
    }
    let region = content_region(raw);
    Some(Pixels::new(crate::core::scale_region(
        asset.get(),
        raw.width,
        raw.height,
        Some(region),
        raw.bilinear,
    )))
}

pub(crate) fn content_cpu(
    ctx: &GpuContext,
    layers: &HashMap<&LayerId, &Layer>,
    textures: &mut TextureStore,
    contents: &Contents,
    id: &LayerId,
    content: &Content,
) -> Result<Texture, Diag> {
    let mut texture = if !contents.contains_key(id) {
        let layer = layers.get(id).copied();
        match layer.map(|layer| &layer.texture) {
            Some(TextureRef::Asset(key)) => textures.resolve(key).cloned()?,
            Some(TextureRef::Movie { asset, frame }) => textures.resolve_movie(asset, *frame).cloned()?,
            Some(TextureRef::SolidBlack1x1) => {
                let rgba = layer.and_then(|layer| layer.fill).unwrap_or(SOLID_BLACK_PX);
                return Ok(Texture {
                    width: content.width,
                    height: content.height,
                    rgba: rgba.repeat(content.width as usize * content.height as usize),
                });
            }
            _ => read_back(ctx, content)?,
        }
    } else {
        read_back(ctx, content)?
    };
    if !content.is_identity() {
        let (x0, y0, x1, y1) = content_region(content);
        texture = crate::core::scale_region(
            &texture,
            content.width,
            content.height,
            Some((x0, y0, x1, y1)),
            content.bilinear,
        );
    } else if texture.width != content.width || texture.height != content.height {
        texture = crate::core::scale_region(&texture, content.width, content.height, None, false);
    }
    Ok(texture)
}

pub(super) fn read_back(ctx: &GpuContext, content: &Content) -> Result<Texture, Diag> {
    let surface =
        crate::wgpu::readback::read_texture(ctx, &content.tex.texture, content.tex.width, content.tex.height)?;
    Ok(Texture {
        width: surface.width,
        height: surface.height,
        rgba: surface.rgba,
    })
}

pub(super) fn base_token_of(
    targets: &TargetSet,
    id: &LayerId,
    layer: Option<&yu_gfx::Layer>,
    fallback: Option<&TextureRef>,
) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    fnv_bytes(&mut hash, id.as_bytes());

    fnv_mix(&mut hash, layer.map_or(256, |layer| layer.alpha as u16 as u64));

    let live = layer
        .map(|layer| &layer.texture)
        .filter(|texture| !matches!(texture, TextureRef::None));
    let texture = match (live, fallback) {
        (Some(live), Some(fallback)) if *live != *fallback => Some(fallback),
        (Some(live), _) => Some(live),
        (None, fallback) => fallback,
    };
    match texture {
        Some(TextureRef::Movie { asset, frame }) => {
            fnv_mix(&mut hash, 6);
            fnv_bytes(&mut hash, asset);
            fnv_mix(&mut hash, u64::from(*frame));
        }
        Some(TextureRef::Asset(key)) => {
            fnv_mix(&mut hash, 1);
            fnv_bytes(&mut hash, key);
        }
        Some(TextureRef::SolidBlack1x1) => {
            fnv_mix(&mut hash, 2);
            if let Some(px) = layer.and_then(|layer| layer.fill) {
                fnv_mix(&mut hash, 7);
                for b in px {
                    fnv_mix(&mut hash, u64::from(b));
                }
            }
        }
        Some(TextureRef::Snapshot(copy_id)) => {
            fnv_mix(&mut hash, 3);
            fnv_mix(&mut hash, copy_id.0);

            fnv_mix(&mut hash, targets.snapshot(*copy_id).map_or(0, |target| target.id));
        }
        Some(TextureRef::Offscreen(group)) => {
            fnv_mix(&mut hash, 4);
            fnv_bytes(&mut hash, group.as_bytes());
            fnv_mix(&mut hash, targets.offscreen(group).map_or(0, |target| target.id));
        }
        Some(TextureRef::None) | None => fnv_mix(&mut hash, 5),
    }
    hash
}

pub(crate) struct TextPassInput<'a> {
    pub(crate) ctx: &'a GpuContext,
    pub(crate) frame: &'a CompositorFrame,
    pub(crate) layers: &'a HashMap<&'a LayerId, &'a Layer>,
    pub(crate) textures: &'a mut TextureStore,
    pub(crate) gpu: &'a mut TextureCache,
    pub(crate) pipelines: &'a mut PipelineCache,
    pub(crate) surfaces: &'a mut LayerSurfaces,
    pub(crate) contents: &'a mut Contents,
    pub(crate) bases: &'a mut BTreeMap<(LayerId, u64), Rc<TexRef>>,
    pub(crate) text_uploads: &'a mut TextUploads,
    pub(crate) text: &'a mut TextComposer,
    pub(crate) acc: &'a mut Accum,
    pub(crate) targets: &'a TargetSet,
    pub(crate) text_gpu: Option<&'a mut crate::wgpu::text_gpu::TextGpuRenderer>,
    pub(crate) passes: &'a mut Vec<crate::wgpu::frame::passes::PlannedPass>,
    pub(crate) vertices: &'a mut Vec<crate::wgpu::textures::Vertex>,
    pub(crate) views: &'a mut rustc_hash::FxHashMap<u64, wgpu::TextureView>,
    pub(crate) textures_map: &'a mut rustc_hash::FxHashMap<u64, wgpu::Texture>,
}

pub(crate) fn apply_text(input: TextPassInput<'_>) {
    let TextPassInput {
        ctx,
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
        mut text_gpu,
        passes,
        vertices,
        views,
        textures_map,
    } = input;
    let mut ids: BTreeSet<LayerId> = frame.text_draws.iter().map(|d| d.target.clone()).collect();
    if let Some(layout) = &frame.text_layout
        && let Some(target) = &layout.target
    {
        ids.insert(target.clone());
    }

    let mut draws_by_target: HashMap<&LayerId, Vec<&yu_gfx::TextDraw>> = HashMap::new();
    for draw in frame.text_draws.iter() {
        draws_by_target.entry(&draw.target).or_default().push(draw);
    }
    for id in ids {
        apply_text_for_layer(layer::TextLayerInput {
            id,
            frame,
            layers,
            textures: &mut *textures,
            gpu: &mut *gpu,
            pipelines: &mut *pipelines,
            surfaces: &mut *surfaces,
            contents: &mut *contents,
            bases: &mut *bases,
            text_uploads: &mut *text_uploads,
            text: &mut *text,
            acc: &mut *acc,
            targets,
            text_gpu: text_gpu.as_deref_mut(),
            passes: &mut *passes,
            vertices: &mut *vertices,
            views: &mut *views,
            textures_map: &mut *textures_map,
            draws_by_target: &draws_by_target,
            ctx,
        });
    }
}

pub(crate) fn text_signature(
    draws: &[&yu_gfx::TextDraw],
    layout: Option<&yu_gfx::TextLayoutFrame>,
    dims: (u32, u32),
) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    fnv_mix(&mut hash, u64::from(dims.0));
    fnv_mix(&mut hash, u64::from(dims.1));
    for draw in draws {
        fnv_bytes(&mut hash, &draw.bytes);
        fnv_mix(&mut hash, draw.x as u64);
        fnv_mix(&mut hash, draw.y as u64);
        fnv_mix(&mut hash, draw.set as u64);
        fnv_mix(&mut hash, draw.bno.map_or(u64::MAX, |v| v as u64));
        fnv_mix(&mut hash, u64::from(draw.style.color));
        fnv_mix(&mut hash, draw.style.size_x as u64);
        fnv_mix(&mut hash, draw.style.size_y as u64);
        fnv_mix(&mut hash, u64::from(draw.style.bold));
        fnv_mix(&mut hash, u64::from(draw.style.antialias));
        fnv_mix(&mut hash, draw.style.draw_mode as u64);
        fnv_mix(&mut hash, draw.style.gradation as u64);
        if let Some(name) = &draw.style.name {
            fnv_bytes(&mut hash, name);
        }
        fnv_mix(&mut hash, draw.style.font_no.map_or(u64::MAX, |v| v as u64));
        if let Some(image) = &draw.image {
            fnv_bytes(&mut hash, &image.asset);
            fnv_mix(&mut hash, u64::from(image.width));
            fnv_mix(&mut hash, u64::from(image.height));
            fnv_mix(&mut hash, image.tint.map_or(u64::MAX, u64::from));

            if let Some((cx, cy, cw, ch)) = image.cell {
                fnv_mix(&mut hash, u64::from(cx));
                fnv_mix(&mut hash, u64::from(cy));
                fnv_mix(&mut hash, u64::from(cw));
                fnv_mix(&mut hash, u64::from(ch));
            } else {
                fnv_mix(&mut hash, u64::MAX);
            }
        }
    }
    if let Some(layout) = layout {
        fnv_mix(&mut hash, layout.glyphs.len() as u64);
        fnv_mix(&mut hash, layout.origin.0 as u64);
        fnv_mix(&mut hash, layout.origin.1 as u64);
        for glyph in &layout.glyphs {
            fnv_bytes(&mut hash, &glyph.bytes);
            fnv_mix(&mut hash, u64::from(glyph.width as u16));
            fnv_mix(&mut hash, u64::from(glyph.height as u16));
            fnv_mix(&mut hash, u64::from(glyph.style.fg));
            fnv_mix(&mut hash, u64::from(glyph.style.bg));
            fnv_mix(&mut hash, u64::from(glyph.style.antialias as u8));
            fnv_mix(&mut hash, u64::from(glyph.style.gradation));
            fnv_mix(&mut hash, u64::from(glyph.style.bold as u8));
            fnv_mix(&mut hash, u64::from(glyph.draw_mode));
            fnv_mix(&mut hash, u64::from(glyph.bno));
            fnv_mix(&mut hash, glyph.x as u64);
            fnv_mix(&mut hash, glyph.y as u64);
            fnv_mix(&mut hash, u64::from(glyph.full));
        }
        fnv_mix(&mut hash, layout.style.size_x as u64);
        fnv_mix(&mut hash, layout.style.size_y as u64);
        fnv_mix(&mut hash, u64::from(layout.style.color));
        fnv_mix(&mut hash, layout.style.draw_mode as u64);
    }
    hash
}
