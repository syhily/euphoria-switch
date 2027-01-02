use yu_diag::Boundary;
use yu_diag::Diag;
use yu_gfx::FrozenAsset;
use yu_gfx::FrozenSurface;
use yu_gfx::HoldKind;
use yu_gfx::WeakStorageHandle;
use yu_gfx::surface::Texture;

use crate::wgpu::surface_sink::shared::SinkShared;
use crate::wgpu::surfaces::GpuPixels;
use crate::wgpu::surfaces::WeakGpuPixels;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct UploadKey {
    pub(crate) storage: usize,
    pub(crate) origin: (u32, u32),
    pub(crate) covered: (u32, u32),
    pub(crate) canvas: (u32, u32),
}

pub(crate) struct ResidentTexture {
    pub(crate) source: WeakStorageHandle,
    pub(crate) texture: WeakGpuPixels,
}

pub(crate) struct UploadedInput {
    pub(crate) source: WeakStorageHandle,
    pub(crate) id: u64,

    pub(crate) bytes: usize,

    pub(crate) tick: u64,

    pub(crate) used: u64,
}

#[cfg(target_os = "horizon")]
pub(crate) const SINK_INPUT_BUDGET_BYTES: usize = 32 * 1024 * 1024;

#[cfg(not(target_os = "horizon"))]
pub(crate) const SINK_INPUT_BUDGET_BYTES: usize = 128 * 1024 * 1024;

pub(crate) type FillKey = (u32, u32, u32, u32, [u8; 4], [u8; 4]);

pub(crate) struct FillInput {
    pub(crate) id: u64,
    pub(crate) bytes: usize,
    pub(crate) used: u64,
}

pub(crate) fn whole_texture(texture: &wgpu::Texture) -> wgpu::TexelCopyTextureInfo<'_> {
    wgpu::TexelCopyTextureInfo {
        texture,
        mip_level: 0,
        origin: wgpu::Origin3d::ZERO,
        aspect: wgpu::TextureAspect::All,
    }
}

pub(crate) enum Either<L, R> {
    Left(L),
    Right(R),
}

fn fill_key(fill: &yu_gfx::FrozenFill) -> FillKey {
    (
        fill.canvas.width,
        fill.canvas.height,
        fill.covered.width,
        fill.covered.height,
        fill.rgba,
        fill.padding,
    )
}

impl UploadKey {
    pub(crate) fn new(asset: &FrozenAsset) -> Self {
        let (origin, covered) = asset.region();
        let canvas = asset.canvas();
        Self {
            storage: asset.storage_identity(),
            origin,
            covered: (covered.width, covered.height),
            canvas: (canvas.width, canvas.height),
        }
    }
}

impl SinkShared {
    pub(crate) fn resident_texture(&self, asset: &FrozenAsset) -> Option<GpuPixels> {
        let entry = self.resident.get(&asset.storage_identity())?;
        if !entry.source.matches(asset) || !asset.is_full() {
            return None;
        }
        entry.texture.upgrade()
    }

    pub(crate) fn resident(&self, source: &FrozenSurface) -> bool {
        let FrozenSurface::Asset(asset) = source else {
            return false;
        };
        self.uploads
            .get(&UploadKey::new(asset))
            .is_some_and(|input| input.source.matches(asset))
            || self.resident_texture(asset).is_some()
            || self.has_text(asset)
    }

    pub(crate) fn input_texture(
        &mut self,
        source: &FrozenSurface,
        pixels: Option<&Texture>,
    ) -> Result<GpuPixels, Diag> {
        let FrozenSurface::Asset(asset) = source else {
            return self.fill_texture(source);
        };
        let identity = UploadKey::new(asset);
        let used = self.next_input_use();
        if let Some(input) = self
            .uploads
            .get_mut(&identity)
            .filter(|input| input.source.matches(asset))
        {
            input.tick = self.tick;
            input.used = used;
            return self
                .gpu
                .shared(input.id, HoldKind::LiveSurface)
                .ok_or_else(|| Diag::fatal("gpu.surface_sink.upload", Boundary::Platform));
        }
        if let Some(texture) = self.resident_texture(asset) {
            return Ok(texture);
        }
        if let Some(texture) = self.text_input(asset)? {
            return Ok(texture);
        }
        let Some(pixels) = pixels else {
            return Err(Diag::recoverable("gpu.surface_sink.source", Boundary::Platform)
                .with_detail("a gpu-resident source lost its texture"));
        };
        let id = self.gpu.upload(
            &self.ctx,
            pixels.width,
            pixels.height,
            &pixels.rgba,
            "surface sink source",
        )?;
        let texture = self
            .gpu
            .shared(id, HoldKind::LiveSurface)
            .ok_or_else(|| Diag::fatal("gpu.surface_sink.upload", Boundary::Platform))?;
        self.stats.upload_bytes = self.stats.upload_bytes.saturating_add(pixels.rgba.len() as u64);
        self.input_bytes = self.input_bytes.saturating_add(pixels.rgba.len());
        self.uploads.insert(
            identity,
            UploadedInput {
                source: asset.weak_storage_handle(),
                id,
                bytes: pixels.rgba.len(),
                tick: self.tick,
                used,
            },
        );
        if self.input_bytes > self.input_budget {
            self.submit();
            self.evict_uploads_to_budget();
        }
        Ok(texture)
    }

    pub(crate) fn next_input_use(&mut self) -> u64 {
        self.input_clock = self.input_clock.wrapping_add(1);
        self.input_clock
    }

    pub(crate) fn release_cold_uploads(&mut self) {
        let tick = self.tick;
        let cold: Vec<UploadKey> = self
            .uploads
            .iter()
            .filter(|(_, input)| input.tick != tick)
            .map(|(identity, _)| *identity)
            .collect();
        for identity in cold {
            if let Some(input) = self.uploads.remove(&identity) {
                self.input_bytes = self.input_bytes.saturating_sub(input.bytes);
                self.drop_input_texture(input.id);
            }
        }
    }

    pub(crate) fn release_fill_inputs(&mut self) {
        let inputs: Vec<FillInput> = self.fill_inputs.drain().map(|(_, input)| input).collect();
        for input in inputs {
            self.input_bytes = self.input_bytes.saturating_sub(input.bytes);
            self.drop_input_texture(input.id);
        }
    }

    pub(crate) fn evict_uploads_to_budget(&mut self) {
        if self.input_bytes <= self.input_budget {
            return;
        }
        while self.input_bytes > self.input_budget {
            let oldest_upload = self
                .uploads
                .iter()
                .min_by_key(|(_, input)| input.used)
                .map(|(identity, input)| (input.used, Either::Left(*identity)));
            let oldest_fill = self
                .fill_inputs
                .iter()
                .min_by_key(|(_, input)| input.used)
                .map(|(key, input)| (input.used, Either::Right(*key)));
            let victim = match (oldest_upload, oldest_fill) {
                (None, None) => break,
                (Some(upload), None) => upload,
                (None, Some(fill)) => fill,
                (Some(upload), Some(fill)) if fill.0 < upload.0 => fill,
                (Some(upload), Some(_)) => upload,
            };
            match victim.1 {
                Either::Left(identity) => {
                    let Some(input) = self.uploads.remove(&identity) else {
                        break;
                    };
                    self.drop_upload(&input);
                }
                Either::Right(key) => {
                    let Some(input) = self.fill_inputs.remove(&key) else {
                        break;
                    };
                    self.input_bytes = self.input_bytes.saturating_sub(input.bytes);
                    self.drop_input_texture(input.id);
                }
            }
        }
    }

    pub(crate) fn drop_upload(&mut self, input: &UploadedInput) {
        self.input_bytes = self.input_bytes.saturating_sub(input.bytes);
        self.drop_input_texture(input.id);
    }

    pub(crate) fn drop_input_texture(&mut self, id: u64) {
        self.gpu.remove(id, &mut self.pipelines);
        if let Some(exact) = &mut self.exact {
            exact.forget_textures(&[id]);
        }
    }

    pub(crate) fn any_input_texture(
        &mut self,
        surface: &FrozenSurface,
        pixels: Option<&Texture>,
    ) -> Result<GpuPixels, Diag> {
        match surface {
            FrozenSurface::Fill(_) => self.fill_pixels_texture(surface),

            FrozenSurface::Asset(_) => self.input_texture(surface, pixels),
        }
    }

    fn fill_pixels_texture(&mut self, source: &FrozenSurface) -> Result<GpuPixels, Diag> {
        let FrozenSurface::Fill(fill) = source else {
            return Err(Diag::recoverable("gpu.surface_sink.source", Boundary::Platform)
                .with_detail("only pixel-backed surfaces execute on the gpu"));
        };
        let key = fill_key(fill);
        let used = self.next_input_use();
        if let Some(input) = self.fill_inputs.get_mut(&key) {
            input.used = used;
            return self
                .gpu
                .shared(input.id, HoldKind::LiveSurface)
                .ok_or_else(|| Diag::fatal("gpu.surface_sink.fill", Boundary::Platform));
        }
        let texture = source.to_texture();
        let id = self.gpu.upload(
            &self.ctx,
            texture.width,
            texture.height,
            &texture.rgba,
            "surface sink fill input",
        )?;
        self.stats.upload_bytes = self.stats.upload_bytes.saturating_add(texture.rgba.len() as u64);
        let shared = self
            .gpu
            .shared(id, HoldKind::LiveSurface)
            .ok_or_else(|| Diag::fatal("gpu.surface_sink.upload", Boundary::Platform))?;
        self.input_bytes = self.input_bytes.saturating_add(texture.rgba.len());
        self.fill_inputs.insert(
            key,
            FillInput {
                id,
                bytes: texture.rgba.len(),
                used,
            },
        );
        Ok(shared)
    }

    pub(crate) fn fill_texture(&mut self, source: &FrozenSurface) -> Result<GpuPixels, Diag> {
        let FrozenSurface::Fill(fill) = source else {
            return Err(Diag::recoverable("gpu.surface_sink.source", Boundary::Platform)
                .with_detail("only pixel-backed surfaces execute on the gpu"));
        };
        if fill.covered != fill.canvas && fill.covered != (yu_gfx::SizeU32 { width: 1, height: 1 }) {
            return Err(Diag::recoverable("gpu.surface_sink.source", Boundary::Platform)
                .with_detail("a cropped fill keeps the cpu kernel"));
        }
        let key = fill_key(fill);
        let used = self.next_input_use();
        if let Some(input) = self.fill_inputs.get_mut(&key) {
            input.used = used;
            return self
                .gpu
                .shared(input.id, HoldKind::LiveSurface)
                .ok_or_else(|| Diag::fatal("gpu.surface_sink.fill", Boundary::Platform));
        }
        let bytes = fill.canvas.width as usize * fill.canvas.height as usize * 4;
        let id = self.gpu.clear_texture(
            &self.ctx,
            fill.canvas.width,
            fill.canvas.height,
            "surface sink fill source",
        )?;
        let base = self
            .gpu
            .shared(id, HoldKind::LiveSurface)
            .ok_or_else(|| Diag::fatal("gpu.surface_sink.fill", Boundary::Platform))?;
        if fill.covered == fill.canvas {
            self.clear_texture(&base, fill.rgba)?;
        } else {
            let dot = self.gpu.clear_texture(&self.ctx, 1, 1, "surface sink fill pixel")?;
            let dot = self
                .gpu
                .shared(dot, HoldKind::LiveSurface)
                .ok_or_else(|| Diag::fatal("gpu.surface_sink.fill", Boundary::Platform))?;
            self.clear_texture(&dot, fill.rgba)?;
            self.clear_texture(&base, fill.padding)?;
            let SinkShared { ctx, encoder, .. } = self;
            let encoder = encoder.get_or_insert_with(|| {
                ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("yu-backend-wgpu surface sink"),
                })
            });
            encoder.copy_texture_to_texture(
                whole_texture(&dot.texture),
                whole_texture(&base.texture),
                wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            );
            let dot_id = dot.id;
            drop(dot);
            self.drop_input_texture(dot_id);
        }
        self.input_bytes = self.input_bytes.saturating_add(bytes);
        self.fill_inputs.insert(key, FillInput { id, bytes, used });
        Ok(base)
    }

    pub(crate) fn clear_texture(&mut self, out: &GpuPixels, rgba: [u8; 4]) -> Result<(), Diag> {
        let SinkShared { ctx, encoder, .. } = self;
        let encoder = encoder.get_or_insert_with(|| {
            ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu surface sink"),
            })
        });
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: &out.view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color {
                    r: f64::from(rgba[0]) / 255.0,
                    g: f64::from(rgba[1]) / 255.0,
                    b: f64::from(rgba[2]) / 255.0,
                    a: f64::from(rgba[3]) / 255.0,
                }),
                store: wgpu::StoreOp::Store,
            },
        })];
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("yu-backend-wgpu surface sink composite clear"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        }));
        Ok(())
    }
}
