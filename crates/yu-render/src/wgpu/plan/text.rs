mod layer;
mod layer_gpu;
mod signature;
mod source;

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::rc::Rc;

pub(super) use signature::text_images_for_draws;
pub(crate) use source::TextSourceInput;
pub(super) use source::source_with_texts;
use yu_gfx::CompositorFrame;
use yu_gfx::ImageOp;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::TextureRef;

use crate::core::SOLID_BLACK_PX;
use crate::core::TextComposer;
use crate::core::Texture;
use crate::core::TextureStore;
use crate::wgpu::device::GpuContext;
use crate::wgpu::passes::Accum;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::plan::CpuBaseInfo;
use crate::wgpu::plan::TextGpuStats;
use crate::wgpu::plan::TextUploads;
use crate::wgpu::plan::content_region;
use crate::wgpu::plan::fnv_bytes;
use crate::wgpu::plan::fnv_mix;
use crate::wgpu::plan::resolve_ref;
use crate::wgpu::plan::text::layer::apply_text_for_layer;
use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;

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
        out.extend(self.layers.values().map(|(_, tex)| tex.id));
    }

    pub(crate) fn visit_textures(&self, visit: &mut impl FnMut(u64, usize)) {
        for (_, tex) in self.layers.values() {
            visit(tex.id, tex.bytes());
        }
    }
}

pub(super) fn asset_identity_base(
    ctx: &GpuContext,
    layers: &HashMap<&LayerId, &Layer>,
    textures: &mut TextureStore,
    gpu: &mut TextureCache,
    targets: &TargetSet,
    bases: &mut BTreeMap<(LayerId, u64), Rc<TexRef>>,
    id: &LayerId,
    raw: &Content,
) -> Option<Rc<Texture>> {
    let layer = layers.get(id).copied()?;
    let TextureRef::Asset(key) = &layer.texture else {
        return None;
    };
    let tex = resolve_ref(
        ctx,
        textures,
        gpu,
        targets,
        id,
        &layer.texture,
        None,
        SOLID_BLACK_PX,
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
    Some(Rc::new(crate::core::scale_region(
        &asset,
        raw.width,
        raw.height,
        Some(region),
        raw.bilinear,
    )))
}

pub(super) fn content_cpu(
    ctx: &GpuContext,
    layers: &HashMap<&LayerId, &Layer>,
    textures: &mut TextureStore,
    contents: &Contents,
    id: &LayerId,
    content: &Content,
) -> Result<(Texture, CpuBaseInfo), String> {
    let mut info = CpuBaseInfo::default();
    let mut texture = if !contents.contains_key(id) {
        let layer = layers.get(id).copied();
        match layer.map(|layer| &layer.texture) {
            Some(TextureRef::Asset(key)) => {
                let t = std::time::Instant::now();
                let texture = textures.resolve(key).cloned().map_err(|diag| diag.code.to_string())?;
                info.asset_us = u64::try_from(t.elapsed().as_micros()).unwrap_or(u64::MAX);
                info.asset_bytes = texture.rgba.len() as u64;
                texture
            }
            Some(TextureRef::Movie { asset, frame }) => {
                let t = std::time::Instant::now();
                let texture = textures
                    .resolve_movie(asset, *frame)
                    .cloned()
                    .map_err(|diag| diag.code.to_string())?;
                info.asset_us = u64::try_from(t.elapsed().as_micros()).unwrap_or(u64::MAX);
                info.asset_bytes = texture.rgba.len() as u64;
                texture
            }
            Some(TextureRef::SolidBlack1x1) => {
                let rgba = layer.and_then(|layer| layer.fill).unwrap_or(SOLID_BLACK_PX);
                return Ok((
                    Texture {
                        width: content.width,
                        height: content.height,
                        rgba: rgba.repeat(content.width as usize * content.height as usize),
                    },
                    info,
                ));
            }
            _ => {
                let t = std::time::Instant::now();
                let texture = read_back(ctx, content)?;
                info.readback_us = u64::try_from(t.elapsed().as_micros()).unwrap_or(u64::MAX);
                info.readbacks = 1;
                texture
            }
        }
    } else {
        let t = std::time::Instant::now();
        let texture = read_back(ctx, content)?;
        info.readback_us = u64::try_from(t.elapsed().as_micros()).unwrap_or(u64::MAX);
        info.readbacks = 1;
        texture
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
    Ok((texture, info))
}

pub(super) fn read_back(ctx: &GpuContext, content: &Content) -> Result<Texture, String> {
    let surface = crate::wgpu::readback::read_texture(ctx, &content.tex.texture, content.tex.width, content.tex.height)
        .map_err(|diag| diag.code.to_string())?;
    Ok(Texture {
        width: surface.width,
        height: surface.height,
        rgba: surface.rgba,
    })
}

pub(super) fn image_signature(image: &ImageOp, source: u64, source2: u64, source3: u64) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    fnv_bytes(&mut hash, image.action.name().as_bytes());
    for value in [image.x, image.y, image.x2, image.y2, image.sx, image.sy] {
        fnv_mix(&mut hash, value.map_or(u64::MAX, f64::to_bits));
    }
    for value in [&image.set, &image.set2] {
        fnv_mix(
            &mut hash,
            value
                .as_ref()
                .and_then(|value| value.as_int())
                .map_or(u64::MAX, |value| value as u64),
        );
    }
    fnv_mix(&mut hash, source);
    fnv_mix(&mut hash, source2);
    fnv_mix(&mut hash, source3);
    fnv_mix(&mut hash, u64::from(image.region_from_fixed));

    fnv_mix(&mut hash, image.source_alpha as u16 as u64);
    fnv_mix(&mut hash, image.target_alpha as u16 as u64);
    hash
}

pub(super) fn base_token_of(
    frame: &CompositorFrame,
    targets: &TargetSet,
    id: &LayerId,
    layer: Option<&yu_gfx::Layer>,
    fallback: Option<&TextureRef>,
) -> u64 {
    let _ = frame;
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

            let snapshot_tex = targets
                .snapshot(*copy_id)
                .map(|target| target.id)
                .or_else(|| targets.snapshot_content(*copy_id).map(|content| content.tex.id));
            fnv_mix(&mut hash, snapshot_tex.unwrap_or(0));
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
    pub(crate) text_gpu: &'a mut Option<crate::wgpu::text_gpu::TextGpuRenderer>,
    pub(crate) text_jobs: &'a mut Vec<crate::wgpu::text_gpu::TextGpuJob>,
    pub(crate) tuning: crate::core::RenderTuning,
}

pub(crate) fn apply_text(input: TextPassInput<'_>) -> (u64, CpuBaseInfo, TextGpuStats) {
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
        text_gpu,
        text_jobs,
        tuning,
    } = input;
    let mut cpu_base_us = 0u64;
    let mut cpu_info = CpuBaseInfo::default();
    let mut gpu_stats = TextGpuStats::default();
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
            text_gpu: &mut *text_gpu,
            text_jobs: &mut *text_jobs,
            tuning,
            draws_by_target: &draws_by_target,
            ctx,
            cpu_base_us: &mut cpu_base_us,
            cpu_info: &mut cpu_info,
            gpu_stats: &mut gpu_stats,
        });
    }

    (cpu_base_us, cpu_info, gpu_stats)
}
