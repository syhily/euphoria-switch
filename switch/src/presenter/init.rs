use yu_render::wgpu::GpuContext;
use yu_render::wgpu::presenter::WindowPresenter;

use crate::gpu::ARROW_PIXELS;
use crate::gpu::ARROW_ROW_BYTES;
use crate::gpu::ARROW_SRC_H;
use crate::gpu::ARROW_SRC_W;
use crate::gpu::HAND_PIXELS;
use crate::gpu::HAND_ROW_BYTES;
use crate::gpu::HAND_SRC_H;
use crate::gpu::HAND_SRC_W;
use crate::gpu::NxWindow;
use crate::gpu::SHADER;
use crate::gpu::pointer_texture;
use crate::gpu::present_pipeline;
use crate::presenter::GpuPresenter;

impl GpuPresenter {
    pub fn new(ctx: &GpuContext) -> Result<Self, String> {
        let surface = ctx
            .instance
            .create_surface(NxWindow)
            .map_err(|error| format!("create Switch surface failed: {error}"))?;
        let (width, height) = NxWindow::size();
        let mut window = WindowPresenter::new(ctx, surface, (width, height), "Switch present", 1)?;
        let capabilities = window.surface.get_capabilities(&ctx.adapter);
        if !capabilities.present_modes.contains(&wgpu::PresentMode::Fifo)
            && capabilities.present_modes.contains(&wgpu::PresentMode::Immediate)
            && window.config.present_mode != wgpu::PresentMode::Immediate
        {
            window.config.present_mode = wgpu::PresentMode::Immediate;
            window.surface.configure(&ctx.device, &window.config);
        }

        let format = window.config.format;
        let layout = ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Switch pointer present layout"),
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
            label: Some("Switch pointer pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let shader = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Switch pointer present shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pointer_pipeline = present_pipeline(
            &ctx.device,
            &pipeline_layout,
            &shader,
            format,
            wgpu::BlendState::ALPHA_BLENDING,
            "Switch pointer pipeline",
        );
        let sampler = ctx.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Switch present sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let (arrow, arrow_view, arrow_bind) = pointer_texture(
            ctx,
            &layout,
            &sampler,
            "Switch arrow pointer",
            ARROW_PIXELS,
            (ARROW_SRC_W, ARROW_SRC_H),
            ARROW_ROW_BYTES,
        );
        let (hand, hand_view, hand_bind) = pointer_texture(
            ctx,
            &layout,
            &sampler,
            "Switch hand pointer",
            HAND_PIXELS,
            (HAND_SRC_W, HAND_SRC_H),
            HAND_ROW_BYTES,
        );
        Ok(Self {
            window,
            device: ctx.device.clone(),
            pointer_pipeline,
            _arrow: arrow,
            _arrow_view: arrow_view,
            arrow_bind,
            _hand: hand,
            _hand_view: hand_view,
            hand_bind,
        })
    }
}
