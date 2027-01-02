mod atlas;

use std::collections::BTreeMap;
use std::rc::Rc;

use atlas::GlyphAtlas;
pub use atlas::GlyphKeyCache;
use yu_diag::Diag;
use yu_gfx::BlendMode;
use yu_gfx::LayerId;

use crate::core::report::code_diag;
use crate::wgpu::device::GpuContext;
use crate::wgpu::frame::passes::Draw;
use crate::wgpu::frame::passes::DrawKind;
use crate::wgpu::frame::passes::PlannedPass;
use crate::wgpu::frame::passes::PlannedTarget;
use crate::wgpu::frame::passes::QuadRectF;
use crate::wgpu::frame::passes::push_quad_uv;
use crate::wgpu::pipelines::FilterKind;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::Vertex;

pub(crate) struct TextLayerInput<'a> {
    pub cache_key: Option<(&'a LayerId, u64)>,
    pub base: Rc<TexRef>,
    pub base_uv: [f32; 4],
    pub base_filter: FilterKind,
    pub width: u32,
    pub height: u32,
    pub placements: &'a [crate::core::GlyphPlacement],
    pub vertices: &'a mut Vec<Vertex>,
}

struct Entry {
    identity: u64,
    target: Rc<TexRef>,
    bytes: usize,
    last_use: u64,
}

pub(crate) struct TextGpuRenderer {
    cache: BTreeMap<LayerId, Entry>,
    atlas: GlyphAtlas,
    budget_bytes: usize,
    sink_retired: Vec<u64>,
    clock: u64,
}

#[cfg(target_os = "horizon")]
pub(crate) const TEXT_GPU_BUDGET_BYTES: usize = 32 * 1024 * 1024;
#[cfg(not(target_os = "horizon"))]
pub(crate) const TEXT_GPU_BUDGET_BYTES: usize = 128 * 1024 * 1024;
pub(super) const TEXT_GPU_MAX_ENTRIES: usize = 32;
const GLYPH_VERTEX_BYTES: usize = 6 * 20;

fn tint_rgb(tint: yu_font::Rgb) -> [u8; 3] {
    [tint.r, tint.g, tint.b]
}

impl TextGpuRenderer {
    pub(crate) fn new() -> Self {
        Self {
            cache: BTreeMap::new(),
            atlas: GlyphAtlas::new(),
            budget_bytes: TEXT_GPU_BUDGET_BYTES,
            sink_retired: Vec::new(),
            clock: 0,
        }
    }

    pub(crate) fn begin_frame(&mut self, pipelines: &mut PipelineCache) {
        self.atlas.begin_frame();
        for id in self.atlas.retired_pages.drain(..) {
            pipelines.forget_texture(id);
            self.sink_retired.push(id);
        }
    }

    pub(crate) fn take_sink_retired(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.sink_retired)
    }

    pub(crate) fn cached(&mut self, layer: &LayerId, identity: u64) -> Option<Rc<TexRef>> {
        let entry = self.cache.get_mut(layer)?;
        if entry.identity != identity {
            return None;
        }
        self.clock += 1;
        entry.last_use = self.clock;
        Some(Rc::clone(&entry.target))
    }

    pub(crate) fn clear(&mut self) {
        self.cache.clear();
        self.atlas = GlyphAtlas::new();
    }

    pub(crate) fn holds_texture(&self, id: u64) -> Vec<&'static str> {
        let mut holders = Vec::new();
        if self.cache.values().any(|entry| entry.target.id == id) {
            holders.push("text_gpu.layer_cache");
        }
        let mut atlas = std::collections::BTreeSet::new();
        self.atlas.live_texture_ids(&mut atlas);
        if atlas.contains(&id) {
            holders.push("text_gpu.atlas");
        }
        holders
    }

    pub(crate) fn set_budgets(&mut self, text_layers: usize, glyph_atlas: usize) {
        self.budget_bytes = text_layers;
        self.atlas.budget_bytes = glyph_atlas;
        self.evict();
    }

    pub(crate) fn budgets(&self) -> (usize, usize) {
        (self.budget_bytes, self.atlas.budget_bytes)
    }

    pub(crate) fn mask_pages(&self) -> (usize, usize) {
        self.atlas.mask_pages()
    }

    pub(crate) fn live_bytes(&self) -> usize {
        self.atlas.page_bytes() + self.cache.values().map(|entry| entry.bytes).sum::<usize>()
    }

    pub(crate) fn live_texture_ids(&self, out: &mut std::collections::BTreeSet<u64>) {
        self.visit_textures(&mut |id, _| {
            out.insert(id);
        });
    }

    pub(crate) fn visit_textures(&self, visit: &mut impl FnMut(u64, usize)) {
        self.atlas.visit_textures(visit);
    }

    pub(crate) fn build(
        &mut self,
        ctx: &GpuContext,
        pipelines: &mut PipelineCache,
        surfaces: &mut LayerSurfaces,
        input: TextLayerInput<'_>,
    ) -> Result<(Rc<TexRef>, PlannedPass), Diag> {
        let TextLayerInput {
            cache_key,
            base,
            base_uv,
            base_filter,
            width,
            height,
            placements,
            vertices,
        } = input;
        if width == 0 || height == 0 || placements.is_empty() {
            return Err(code_diag("text.gpu.no_glyphs"));
        }
        pipelines.ensure_glyph_pipelines(ctx)?;
        let reused = cache_key
            .and_then(|(layer, _)| self.cache.get(layer))
            .filter(|entry| entry.target.width == width && entry.target.height == height && entry.target.id != base.id)
            .map(|entry| Rc::clone(&entry.target));
        let target = match reused {
            Some(target) => target,
            None => surfaces.acquire(ctx, width, height, "text_gpu")?,
        };

        let mut planned = PlannedPass {
            target: Some(PlannedTarget::Surface(target.id)),
            clear: wgpu::Color::TRANSPARENT,
            first_vertex: vertices.len() as u32,
            load: false,
            ..PlannedPass::default()
        };
        pipelines.ensure_bind_group(ctx, base.id, &base.view, base_filter)?;
        push_quad_uv(
            vertices,
            width,
            height,
            QuadRectF {
                x: 0.0,
                y: 0.0,
                width: f64::from(width),
                height: f64::from(height),
                alpha: 1.0,
            },
            base_uv,
        );
        planned.draws.push(Draw {
            blend: BlendMode::Normal,
            pixel_alpha: true,
            constant_blend: false,
            alpha: 1.0,
            texture_id: base.id,
            filter: base_filter,
            kind: DrawKind::Glyph { over: false },
            exact: None,
            sig: None,
        });

        let page = atlas::ATLAS_PAGE as f32;
        let mut glyph_keys = GlyphKeyCache::with_capacity(placements.len());
        for placement in placements {
            let mask = placement.mask.as_ref().map(|mask| {
                (
                    glyph_keys.mask_key_for(&mask.coverage),
                    mask.coverage.as_ref(),
                    mask.tint,
                )
            });
            let glyph = match mask {
                Some((key, coverage, tint)) => {
                    pipelines.ensure_tint_bind_group(ctx, tint_rgb(tint))?;
                    self.atlas.ensure_mask(ctx, key, coverage)?
                }
                None => self
                    .atlas
                    .ensure(ctx, glyph_keys.key_for(&placement.image), &placement.image)?,
            };
            pipelines.ensure_bind_group(ctx, glyph.page_id, &glyph.view, FilterKind::Point)?;
            push_quad_uv(
                vertices,
                width,
                height,
                QuadRectF {
                    x: f64::from(placement.x),
                    y: f64::from(placement.y),
                    width: f64::from(glyph.width),
                    height: f64::from(glyph.height),
                    alpha: 1.0,
                },
                [
                    glyph.x as f32 / page,
                    glyph.y as f32 / page,
                    (glyph.x + glyph.width) as f32 / page,
                    (glyph.y + glyph.height) as f32 / page,
                ],
            );
            planned.draws.push(Draw {
                blend: BlendMode::Normal,
                pixel_alpha: true,
                constant_blend: false,
                alpha: 1.0,
                texture_id: glyph.page_id,
                filter: FilterKind::Point,
                kind: match placement.mask.as_ref() {
                    Some(mask) => DrawKind::GlyphMask {
                        over: placement.blend,
                        tint: tint_rgb(mask.tint),
                    },
                    None => DrawKind::Glyph { over: placement.blend },
                },
                exact: None,
                sig: None,
            });
        }

        if let Some((layer, identity)) = cache_key {
            let bytes = (width as usize) * (height as usize) * 4 + placements.len() * GLYPH_VERTEX_BYTES;
            self.clock += 1;
            self.cache.insert(
                layer.clone(),
                Entry {
                    identity,
                    target: Rc::clone(&target),
                    bytes,
                    last_use: self.clock,
                },
            );
            self.evict();
        }
        Ok((target, planned))
    }

    fn evict(&mut self) {
        while self.cache.len() > TEXT_GPU_MAX_ENTRIES
            || self.cache.values().map(|e| e.bytes).sum::<usize>() > self.budget_bytes
        {
            let victim = self
                .cache
                .iter()
                .min_by_key(|(_, entry)| entry.last_use)
                .map(|(id, _)| id.clone());
            let Some(victim) = victim else {
                break;
            };
            self.cache.remove(&victim);
        }
    }
}
