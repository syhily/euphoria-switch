use std::cell::RefCell;
use std::rc::Rc;
use std::rc::Weak;

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_gfx::FrozenAsset;
use yu_gfx::FrozenSurface;
use yu_gfx::Pixels;
use yu_gfx::WeakStorageHandle;
use yu_gfx::surface::Texture;
use yu_gfx::surface::session::GpuSurface;
use yu_gfx::surface::version::gpu_surface_with_region;

use crate::core::GlyphPlacement;
use crate::wgpu::surface_sink::ProducedTexture;
use crate::wgpu::surface_sink::ResidentTexture;
use crate::wgpu::surface_sink::SinkShared;
use crate::wgpu::surfaces::TexRef;

pub(crate) struct TextBatch {
    pub(crate) base: Rc<TexRef>,
    pub(crate) placements: Vec<GlyphPlacement>,
}

pub(crate) enum TextVersion {
    Prefix { batch: Rc<RefCell<TextBatch>>, end: usize },
    Rendered(Rc<TexRef>),
}

impl TextVersion {
    fn holds_texture(&self, id: u64) -> bool {
        match self {
            Self::Prefix { batch, .. } => batch.borrow().base.id == id,
            Self::Rendered(texture) => texture.id == id,
        }
    }

    fn read(&mut self, sink: &mut SinkShared) -> Result<Pixels, Diag> {
        match self.render(sink) {
            Ok(texture) => sink.read_back(&texture),
            Err(diag) => {
                let Self::Prefix { batch, end } = self else {
                    return Err(diag);
                };
                if !matches!(diag.code.as_ref(), "gpu.surface.budget" | "gpu.surface.too_large") {
                    return Err(diag);
                }
                let batch = batch.borrow();
                let mut pixels = sink
                    .read_back(&batch.base)?
                    .take_exclusive()
                    .unwrap_or_else(|shared| shared.get().clone());
                for glyph in &batch.placements[..*end] {
                    glyph.image.draw_onto(
                        &mut pixels.rgba,
                        pixels.width,
                        pixels.height,
                        glyph.x,
                        glyph.y,
                        glyph.blend,
                    );
                }
                Ok(Pixels::new(pixels))
            }
        }
    }

    fn render(&mut self, sink: &mut SinkShared) -> Result<Rc<TexRef>, Diag> {
        match self {
            Self::Rendered(texture) => Ok(Rc::clone(texture)),
            Self::Prefix { batch, end } => {
                let target = {
                    let batch = batch.borrow();
                    sink.render_text(&batch.base, &batch.placements[..*end])?
                };
                sink.stats.text_materialized = sink.stats.text_materialized.saturating_add(1);
                *self = Self::Rendered(Rc::clone(&target));
                Ok(target)
            }
        }
    }
}

pub(crate) struct PendingText {
    pub(crate) source: WeakStorageHandle,
    pub(crate) version: Weak<RefCell<TextVersion>>,
}

impl SinkShared {
    fn text_version(&self, asset: &FrozenAsset) -> Option<Rc<RefCell<TextVersion>>> {
        let pending = self.text_versions.get(&asset.storage_identity())?;
        if !pending.source.matches(asset) || !asset.is_full() {
            return None;
        }
        pending.version.upgrade()
    }

    pub(super) fn holds_text_texture(&self, id: u64) -> bool {
        self.text_versions
            .values()
            .filter_map(|pending| pending.version.upgrade())
            .any(|version| version.borrow().holds_texture(id))
    }

    pub(super) fn has_text(&self, asset: &FrozenAsset) -> bool {
        self.text_version(asset).is_some()
    }

    pub(super) fn text_input(&mut self, asset: &FrozenAsset) -> Result<Option<Rc<TexRef>>, Diag> {
        self.text_version(asset)
            .map(|version| version.borrow_mut().render(self))
            .transpose()
    }

    fn appendable(&self, source: &FrozenSurface) -> Option<Rc<RefCell<TextBatch>>> {
        let FrozenSurface::Asset(asset) = source else {
            return None;
        };
        let version = self.text_version(asset)?;
        let version = version.borrow();
        let TextVersion::Prefix { batch, end } = &*version else {
            return None;
        };
        (*end == batch.borrow().placements.len()).then(|| Rc::clone(batch))
    }

    pub(super) fn queue_text(
        &mut self,
        source: &FrozenSurface,
        pixels: Option<&Texture>,
        placements: Vec<GlyphPlacement>,
    ) -> Result<GpuSurface, Diag> {
        let batch = match self.appendable(source) {
            Some(batch) => batch,
            None => Rc::new(RefCell::new(TextBatch {
                base: self.input_texture(source, pixels)?,
                placements: Vec::new(),
            })),
        };
        let end = {
            let mut batch = batch.borrow_mut();
            batch.placements.extend(placements);
            batch.placements.len()
        };
        let version = Rc::new(RefCell::new(TextVersion::Prefix { batch, end }));
        let pending = Rc::downgrade(&version);
        let region_version = Rc::clone(&version);
        let owner = Weak::clone(&self.owner);
        let read = Rc::new(move || {
            let owner = owner
                .upgrade()
                .ok_or_else(|| Diag::recoverable("gpu.surface_sink.released", Boundary::Platform))?;
            let mut sink = owner.borrow_mut();
            version.borrow_mut().read(&mut sink)
        });
        let owner = Weak::clone(&self.owner);
        let read_region = Rc::new(move |region| {
            let owner = owner
                .upgrade()
                .ok_or_else(|| Diag::recoverable("gpu.surface_sink.released", Boundary::Platform))?;
            let mut sink = owner.borrow_mut();
            let texture = region_version.borrow_mut().render(&mut sink)?;
            sink.read_back_region(&texture, region)
        });
        let surface = Rc::new(gpu_surface_with_region(
            source.canvas(),
            source.size(),
            read,
            Some(read_region),
        ));
        if let FrozenSurface::Asset(asset) = &*surface {
            self.text_versions.insert(
                asset.storage_identity(),
                PendingText {
                    source: asset.weak_storage_handle(),
                    version: pending,
                },
            );
        }
        self.stats.executed = self.stats.executed.saturating_add(1);
        self.stats.text_deferred = self.stats.text_deferred.saturating_add(1);
        Ok(GpuSurface {
            surface,
            alpha_aware: None,
        })
    }

    pub(super) fn finish_text(&mut self) {
        if self.text_versions.is_empty() {
            return;
        }
        let mut versions = std::mem::take(&mut self.text_versions);
        for (identity, pending) in versions.drain() {
            let Some(version) = pending.version.upgrade() else {
                continue;
            };
            let texture = match version.borrow_mut().render(self) {
                Ok(texture) => texture,
                Err(diag) => {
                    log::warn!(target: "yu-render", "[surface-sink] text materialization failed: {diag}");
                    continue;
                }
            };
            self.resident.insert(
                identity,
                ResidentTexture {
                    source: pending.source.clone(),
                    texture: Rc::downgrade(&texture),
                },
            );
            self.produced.push(ProducedTexture {
                tick: self.tick,
                identity,
                source: pending.source,
                texture,
            });
        }
        self.text_versions = versions;
    }
}

pub(crate) fn vertex_stride() -> u64 {
    std::mem::size_of::<crate::wgpu::textures::Vertex>() as u64
}

impl SinkShared {
    pub(crate) fn text_placements(
        &self,
        draw: &yu_gfx::TextDraw,
        canvas: yu_gfx::SizeU32,
    ) -> Result<Vec<crate::core::GlyphPlacement>, Diag> {
        let placements = self
            .text
            .borrow_mut()
            .collect_glyphs_skipping_missing(draw)
            .map_err(|reason| Diag::recoverable("gpu.surface_sink.text", Boundary::Platform).with_detail(reason))?
            .0;
        Ok(placements
            .into_iter()
            .filter(|placement| {
                let fits = i64::from(placement.x) + i64::from(placement.image.width) <= i64::from(canvas.width)
                    && i64::from(placement.y) + i64::from(placement.image.height) <= i64::from(canvas.height);
                !placement.image.is_empty() && fits
            })
            .collect())
    }

    pub(crate) fn render_text(
        &mut self,
        base: &Rc<TexRef>,
        placements: &[crate::core::GlyphPlacement],
    ) -> Result<Rc<TexRef>, Diag> {
        let mut vertices = Vec::new();
        let (target, mut planned) = self.text_gpu.borrow_mut().build(
            &self.ctx,
            &mut self.pipelines,
            &mut self.surfaces,
            crate::wgpu::text_gpu::TextLayerInput {
                cache_key: None,
                base: Rc::clone(base),
                base_uv: [0.0, 0.0, 1.0, 1.0],
                base_filter: crate::wgpu::pipelines::FilterKind::Point,
                width: base.width,
                height: base.height,
                placements,
                vertices: &mut vertices,
            },
        )?;
        let (vertex_buffer, first_vertex) = self.write_vertices(bytemuck::cast_slice(&vertices))?;
        planned.first_vertex += first_vertex;
        let SinkShared { pipelines, encoder, .. } = self;
        let encoder = encoder.get_or_insert_with(|| {
            self.ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu surface sink"),
            })
        });
        crate::wgpu::render::encode::pass::encode_quad_draw_run(
            crate::wgpu::render::encode::pass::QuadDrawRun {
                pipelines,
                vertex_buffer: Some(&vertex_buffer),
                target_view: &target.view,
                pass: &planned,
                index: 0,
                next_load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            },
            encoder,
        )?;
        Ok(target)
    }
}
