use naga::ShaderStage;
pub use yu_gfx::ViewportRect;
pub use yu_gfx::fit_viewport_rect;
use yu_shader::plan;
use yu_shader::plan::Program;

use crate::wgpu::GpuContext;
use crate::wgpu::device::ProgramModules;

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
            entries: &yu_shader::layouts::quad_entries(),
        });
        let pipeline_layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("window present pipeline layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let modules = ctx.create_program_shader_module(yu_shader::plan::Program::Present);
        let pipeline = Self::pipeline(ctx, &pipeline_layout, &modules, format, wgpu::BlendState::REPLACE)?;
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
        })
    }

    fn pipeline(
        ctx: &GpuContext,
        layout: &wgpu::PipelineLayout,
        modules: &ProgramModules,
        format: wgpu::TextureFormat,
        blend: wgpu::BlendState,
    ) -> Result<wgpu::RenderPipeline, String> {
        const LABEL: &str = "window present pipeline";
        let stage = |stage: ShaderStage, entry: &'static str| {
            plan::render_stage(Program::Present, stage, None).filter(|variant| variant.entry == entry)
        };
        let precompiled = stage(ShaderStage::Vertex, "vs_main")
            .and_then(|variant| modules.precompiled(variant))
            .zip(stage(ShaderStage::Fragment, "fs_main").and_then(|variant| modules.precompiled(variant)));
        let targets = [Some(wgpu::ColorTargetState {
            format,
            blend: Some(blend),
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let descriptor =
            |vertex_module, fragment_module| Self::descriptor(layout, &targets, vertex_module, fragment_module);
        let pipeline = match precompiled {
            Some((vertex_module, fragment_module)) => {
                match ctx.create_render_pipeline(&descriptor(vertex_module, fragment_module)) {
                    Ok(pipeline) => pipeline,
                    Err(first) => {
                        let fallback =
                            || ctx.create_render_pipeline_fallback(&descriptor(&modules.base, &modules.base));
                        ctx.retry_without_precompiled(LABEL, first, fallback)
                            .map_err(|error| error.to_string())?
                    }
                }
            }
            None => ctx
                .create_render_pipeline(&descriptor(&modules.base, &modules.base))
                .map_err(|error| error.to_string())?,
        };
        Ok(pipeline)
    }

    fn descriptor<'a>(
        layout: &'a wgpu::PipelineLayout,
        targets: &'a [Option<wgpu::ColorTargetState>],
        vertex_module: &'a wgpu::ShaderModule,
        fragment_module: &'a wgpu::ShaderModule,
    ) -> wgpu::RenderPipelineDescriptor<'a> {
        wgpu::RenderPipelineDescriptor {
            label: Some("window present pipeline"),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: vertex_module,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: fragment_module,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets,
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        }
    }

    pub fn overlay_pipeline(&self, ctx: &GpuContext) -> Result<wgpu::RenderPipeline, String> {
        let layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("window overlay layout"),
            bind_group_layouts: &[Some(&self.bind_group_layout)],
            immediate_size: 0,
        });
        let modules = ctx.create_program_shader_module(Program::Present);
        Self::pipeline(
            ctx,
            &layout,
            &modules,
            self.config.format,
            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
        )
    }

    pub fn overlay_binding(&self, ctx: &GpuContext, texture: &wgpu::Texture) -> wgpu::BindGroup {
        self.make_bind_group(ctx, texture, "window overlay")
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
        let Some(tex) = self.cpu_texture.as_ref() else {
            return Ok(false);
        };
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
        if self.cpu_bind_group.is_none() {
            self.cpu_bind_group = Some(self.make_bind_group(ctx, tex, "cpu frame present bind group"));
        }
        let drawable = (self.config.width.max(1), self.config.height.max(1));
        let rect = fit_viewport_rect(
            f64::from(drawable.0),
            f64::from(drawable.1),
            f64::from(src_w),
            f64::from(src_h),
        );
        let out = self.draw_frame(ctx, self.cpu_bind_group.as_ref(), None, &rect)?;
        if out {
            self.needs_present = false;
        }
        Ok(out)
    }

    fn ensure_cpu_texture(&mut self, ctx: &GpuContext, width: u32, height: u32) {
        if self
            .cpu_texture
            .as_ref()
            .is_some_and(|t| t.width() == width && t.height() == height)
        {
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
    }

    fn make_bind_group(&self, ctx: &GpuContext, texture: &wgpu::Texture, label: &str) -> wgpu::BindGroup {
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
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
        })
    }

    fn acquire_frame(&self, ctx: &GpuContext) -> Result<Option<wgpu::SurfaceTexture>, String> {
        match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                Ok(Some(frame))
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&ctx.device, &self.config);
                match self.surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                        Ok(Some(frame))
                    }
                    other => {
                        log::warn!(target: "yu-render", "surface reacquire deferred: {other:?}");
                        Ok(None)
                    }
                }
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => Ok(None),
            other => {
                log::warn!(target: "yu-render", "surface acquire deferred: {other:?}");
                Ok(None)
            }
        }
    }

    fn draw_frame(
        &self,
        ctx: &GpuContext,
        bind_group: Option<&wgpu::BindGroup>,
        overlay: Option<PresentOverlay<'_>>,
        rect: &ViewportRect,
    ) -> Result<bool, String> {
        let Some(frame) = self.acquire_frame(ctx)? else {
            return Ok(false);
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
        Ok(true)
    }

    pub fn reset_bindings(&mut self) {
        self.bound_screen_id = None;
        self.screen_bind_group = None;
        self.needs_present = true;
    }

    pub fn swapchain_bytes(&self) -> u64 {
        let bytes_per_pixel = u64::from(self.config.format.block_copy_size(None).unwrap_or(4));
        u64::from(self.config.width) * u64::from(self.config.height) * bytes_per_pixel * 3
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
        let Some((_, tex_w, tex_h, _)) = screen else {
            return Ok(false);
        };
        let rect = fit_viewport_rect(
            f64::from(self.config.width.max(1)),
            f64::from(self.config.height.max(1)),
            f64::from(tex_w),
            f64::from(tex_h),
        );
        self.present_with_overlay_in(ctx, screen, content_changed, overlay, rect)
    }

    pub fn present_with_overlay_in(
        &mut self,
        ctx: &GpuContext,
        screen: Option<(u64, u32, u32, &wgpu::Texture)>,
        content_changed: bool,
        overlay: Option<PresentOverlay<'_>>,
        rect: ViewportRect,
    ) -> Result<bool, String> {
        if !self.needs_present && !content_changed {
            return Ok(false);
        }
        let Some((id, _, _, texture)) = screen else {
            return Ok(false);
        };
        if self.bound_screen_id != Some(id) {
            self.screen_bind_group = Some(self.make_bind_group(ctx, texture, "window screen bind group"));
            self.bound_screen_id = Some(id);
        }
        let out = self.draw_frame(ctx, self.screen_bind_group.as_ref(), overlay, &rect)?;
        if out {
            self.needs_present = false;
        }
        Ok(out)
    }
}

pub struct PresentOverlay<'a> {
    pub pipeline: &'a wgpu::RenderPipeline,
    pub bind_group: &'a wgpu::BindGroup,
    pub viewport: Option<(f32, f32, f32, f32)>,
}
