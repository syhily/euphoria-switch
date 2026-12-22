use crate::wgpu::GpuContext;

const PRESENT_WGSL: &str = include_str!("shaders/present.wgsl");

pub struct WindowPresenter {
    pub surface: wgpu::Surface<'static>,
    pub config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    bound_screen_id: Option<u64>,
    screen_bind_group: Option<wgpu::BindGroup>,
    needs_present: bool,
    cpu_texture: Option<wgpu::Texture>,
    cpu_bind_group: Option<wgpu::BindGroup>,
    cpu_bind_group_tex_id: Option<u64>,
    cpu_texture_id: u64,
}

impl WindowPresenter {
    pub fn new(
        ctx: &GpuContext,
        surface: wgpu::Surface<'static>,
        size: (u32, u32),
        label: &'static str,
        desired_maximum_frame_latency: u32,
    ) -> Result<Self, String> {
        let caps = surface.get_capabilities(&ctx.adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| *f == wgpu::TextureFormat::Bgra8Unorm)
            .or_else(|| {
                caps.formats
                    .iter()
                    .copied()
                    .find(|f| *f == wgpu::TextureFormat::Rgba8Unorm)
            })
            .or_else(|| caps.formats.first().copied())
            .ok_or_else(|| format!("{label}: surface reported no formats"))?;

        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Fifo) {
            wgpu::PresentMode::Fifo
        } else {
            caps.present_modes.first().copied().unwrap_or(wgpu::PresentMode::Fifo)
        };
        let alpha_mode = caps
            .alpha_modes
            .iter()
            .copied()
            .find(|mode| *mode == wgpu::CompositeAlphaMode::Opaque)
            .or_else(|| caps.alpha_modes.first().copied())
            .unwrap_or(wgpu::CompositeAlphaMode::Opaque);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.0.max(1),
            height: size.1.max(1),
            present_mode,
            desired_maximum_frame_latency,
            alpha_mode,
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(&ctx.device, &config);

        let bind_group_layout = ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("window present bind group layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("window present pipeline layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let shader = ctx.create_shader_module("window present shader", PRESENT_WGSL);
        let pipeline = ctx.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("window present pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let sampler = ctx.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("window present sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        Ok(Self {
            surface,
            config,
            pipeline,
            bind_group_layout,
            sampler,
            bound_screen_id: None,
            screen_bind_group: None,
            needs_present: true,
            cpu_texture: None,
            cpu_bind_group: None,
            cpu_bind_group_tex_id: None,
            cpu_texture_id: 1,
        })
    }

    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let width = width.max(1);
        let height = height.max(1);
        if self.config.width != width || self.config.height != height {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(device, &self.config);
            self.needs_present = true;
        }
    }

    pub fn present_cpu_rgba(&mut self, ctx: &GpuContext, rgba: &[u8], src_w: u32, src_h: u32) -> Result<bool, String> {
        if src_w == 0 || src_h == 0 || rgba.len() < (src_w as usize) * (src_h as usize) * 4 {
            return Err("invalid RGBA frame dimensions".to_string());
        }
        self.ensure_cpu_texture(ctx, src_w, src_h);
        if let Some(tex) = &self.cpu_texture {
            ctx.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &rgba[..(src_w as usize) * (src_h as usize) * 4],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(src_w * 4),
                    rows_per_image: Some(src_h),
                },
                wgpu::Extent3d {
                    width: src_w,
                    height: src_h,
                    depth_or_array_layers: 1,
                },
            );
        }
        let id = self.cpu_texture_id;
        if let Some(tex) = self.cpu_texture.clone() {
            self.present_texture_with(ctx, id, &tex, src_w, src_h, None)
        } else {
            Ok(false)
        }
    }

    pub fn present_texture_with(
        &mut self,
        ctx: &GpuContext,
        tex_id: u64,
        texture: &wgpu::Texture,
        tex_w: u32,
        tex_h: u32,
        overlay: Option<PresentOverlay<'_>>,
    ) -> Result<bool, String> {
        if self.cpu_bind_group.is_none() || self.cpu_bind_group_tex_id != Some(tex_id) {
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            self.cpu_bind_group = Some(ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("cpu frame present bind group"),
                layout: &self.bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            }));
            self.cpu_bind_group_tex_id = Some(tex_id);
        }
        let bg = self.cpu_bind_group.clone();
        self.present_with_bind_group(ctx, tex_w, tex_h, bg.as_ref(), overlay)
    }

    fn ensure_cpu_texture(&mut self, ctx: &GpuContext, width: u32, height: u32) {
        let reusable = self
            .cpu_texture
            .as_ref()
            .is_some_and(|t| t.width() == width && t.height() == height);
        if reusable {
            return;
        }
        self.cpu_texture = Some(ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cpu frame present texture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            texture_binding_view_dimension: None,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        }));
        self.cpu_bind_group = None;
        self.cpu_bind_group_tex_id = None;
        self.cpu_texture_id = self.cpu_texture_id.wrapping_add(1).max(1);
    }

    pub fn present_with_bind_group(
        &mut self,
        ctx: &GpuContext,
        tex_w: u32,
        tex_h: u32,
        bind_group: Option<&wgpu::BindGroup>,
        overlay: Option<PresentOverlay<'_>>,
    ) -> Result<bool, String> {
        let drawable_w = self.config.width.max(1);
        let drawable_h = self.config.height.max(1);
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&ctx.device, &self.config);
                match self.surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                        frame
                    }
                    other => return Err(format!("surface texture reacquire failed: {other:?}")),
                }
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => return Ok(false),
            other => return Err(format!("surface texture acquire failed: {other:?}")),
        };
        let target_view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("window present encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("window present pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target_view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            if let Some(bg) = bind_group {
                let rect = fit_viewport_rect(
                    f64::from(drawable_w),
                    f64::from(drawable_h),
                    f64::from(tex_w),
                    f64::from(tex_h),
                );
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, bg, &[]);
                pass.set_viewport(
                    rect.x as f32,
                    rect.y as f32,
                    rect.width as f32,
                    rect.height as f32,
                    0.0,
                    1.0,
                );
                pass.draw(0..3, 0..1);
            }
            if let Some(overlay) = overlay {
                pass.set_pipeline(overlay.pipeline);
                pass.set_bind_group(0, overlay.bind_group, &[]);
                if let Some((x, y, w, h)) = overlay.viewport {
                    pass.set_viewport(x, y, w, h, 0.0, 1.0);
                }
                pass.draw(0..3, 0..1);
            }
        }
        ctx.queue.submit([encoder.finish()]);
        ctx.queue.present(frame);
        self.needs_present = false;
        Ok(true)
    }

    pub fn reset_bindings(&mut self) {
        self.bound_screen_id = None;
        self.screen_bind_group = None;
        self.needs_present = true;
    }

    pub fn ensure_screen_bind_group(&mut self, ctx: &GpuContext, screen: (u64, u32, u32, &wgpu::Texture)) {
        let (id, _, _, texture) = screen;
        if self.bound_screen_id != Some(id) {
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            self.screen_bind_group = Some(ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("window screen bind group"),
                layout: &self.bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            }));
            self.bound_screen_id = Some(id);
        }
    }

    pub fn present(
        &mut self,
        ctx: &GpuContext,
        screen: Option<(u64, u32, u32, &wgpu::Texture)>,
    ) -> Result<bool, String> {
        self.present_if_needed(ctx, screen, true)
    }

    pub fn present_if_needed(
        &mut self,
        ctx: &GpuContext,
        screen: Option<(u64, u32, u32, &wgpu::Texture)>,
        content_changed: bool,
    ) -> Result<bool, String> {
        self.present_with_overlay(ctx, screen, content_changed, None)
    }

    pub fn present_with_overlay(
        &mut self,
        ctx: &GpuContext,
        screen: Option<(u64, u32, u32, &wgpu::Texture)>,
        content_changed: bool,
        overlay: Option<PresentOverlay<'_>>,
    ) -> Result<bool, String> {
        if !self.needs_present && !content_changed {
            return Ok(false);
        }
        let Some(screen_tuple) = screen else {
            return Ok(false);
        };
        let (_, tex_w, tex_h, _) = screen_tuple;
        let drawable_w = self.config.width.max(1);
        let drawable_h = self.config.height.max(1);
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&ctx.device, &self.config);
                match self.surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                        frame
                    }
                    other => return Err(format!("surface texture reacquire failed: {other:?}")),
                }
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => return Ok(false),
            other => return Err(format!("surface texture acquire failed: {other:?}")),
        };

        let target_view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("window present encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("window present pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target_view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
                multiview_mask: None,
            });
            self.ensure_screen_bind_group(ctx, screen_tuple);
            if let Some(bind_group) = self.screen_bind_group.as_ref() {
                let rect = fit_viewport_rect(
                    f64::from(drawable_w),
                    f64::from(drawable_h),
                    f64::from(tex_w),
                    f64::from(tex_h),
                );
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, bind_group, &[]);
                pass.set_viewport(
                    rect.x as f32,
                    rect.y as f32,
                    rect.width as f32,
                    rect.height as f32,
                    0.0,
                    1.0,
                );
                pass.draw(0..3, 0..1);
            }
            if let Some(overlay) = overlay {
                pass.set_pipeline(overlay.pipeline);
                pass.set_bind_group(0, overlay.bind_group, &[]);
                if let Some((x, y, w, h)) = overlay.viewport {
                    pass.set_viewport(x, y, w, h, 0.0, 1.0);
                }
                pass.draw(0..3, 0..1);
            }
        }
        ctx.queue.submit([encoder.finish()]);
        ctx.queue.present(frame);
        self.needs_present = false;
        Ok(true)
    }
}

pub struct PresentOverlay<'a> {
    pub pipeline: &'a wgpu::RenderPipeline,
    pub bind_group: &'a wgpu::BindGroup,
    pub viewport: Option<(f32, f32, f32, f32)>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub fn fit_viewport_rect(out_w: f64, out_h: f64, game_w: f64, game_h: f64) -> ViewportRect {
    let out_w = out_w.max(1.0);
    let out_h = out_h.max(1.0);
    let game_w = game_w.max(1.0);
    let game_h = game_h.max(1.0);
    let scale = (out_w / game_w).min(out_h / game_h);
    let width = game_w * scale;
    let height = game_h * scale;
    ViewportRect {
        x: (out_w - width) * 0.5,
        y: (out_h - height) * 0.5,
        width,
        height,
    }
}
