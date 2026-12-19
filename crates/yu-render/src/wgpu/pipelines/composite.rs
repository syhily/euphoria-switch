use yu_diag::Diag;

use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::pipelines::TARGET_FORMAT;
use crate::wgpu::pipelines::layout::fullscreen_pipeline;
use crate::wgpu::pipelines::layout::primitive_state;
impl PipelineCache {
    pub fn ensure_layer_merge_pipeline(&mut self, ctx: &GpuContext) -> Result<(), Diag> {
        if self.layer_merge_pipeline.is_some() {
            return Ok(());
        }
        let pipeline = ctx.checked(code::TARGET, "merge pipeline", || {
            ctx.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                multiview_mask: None,
                label: Some("yu-backend-wgpu merge"),
                layout: Some(&self.layer_merge_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &self.layer_merge_shader,
                    entry_point: Some("vs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                primitive: primitive_state(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &self.layer_merge_shader,
                    entry_point: Some("fs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: TARGET_FORMAT,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                cache: None,
            })
        })?;
        self.layer_merge_pipeline = Some(pipeline);
        self.total_pipelines_created += 1;
        Ok(())
    }

    pub fn layer_merge_pipeline(&self) -> Option<&wgpu::RenderPipeline> {
        self.layer_merge_pipeline.as_ref()
    }

    pub fn ensure_composite_pipeline(&mut self, ctx: &GpuContext) -> Result<(), Diag> {
        if self.composite_pipeline.is_some() {
            return Ok(());
        }
        let pipeline = ctx.checked(code::TARGET, "composite pipeline", || {
            fullscreen_pipeline(
                ctx,
                "yu-backend-wgpu composite",
                &self.composite_shader,
                &self.composite_pipeline_layout,
            )
        })?;
        self.composite_pipeline = Some(pipeline);
        self.total_pipelines_created += 1;
        Ok(())
    }

    pub fn composite_pipeline(&self) -> Option<&wgpu::RenderPipeline> {
        self.composite_pipeline.as_ref()
    }

    pub fn ensure_anchor_transition_pipeline(&mut self, ctx: &GpuContext) -> Result<(), Diag> {
        if self.anchor_transition_pipeline.is_some() {
            return Ok(());
        }
        let pipeline = ctx.checked(code::TARGET, "anchored transition pipeline", || {
            fullscreen_pipeline(
                ctx,
                "yu-backend-wgpu transition anchored",
                &self.anchor_transition_shader,
                &self.anchor_transition_pipeline_layout,
            )
        })?;
        self.anchor_transition_pipeline = Some(pipeline);
        self.total_pipelines_created += 1;
        Ok(())
    }

    pub fn anchor_transition_pipeline(&self) -> Option<&wgpu::RenderPipeline> {
        self.anchor_transition_pipeline.as_ref()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_anchor_transition_bind_group(
        &mut self,
        ctx: &GpuContext,
        base: &wgpu::TextureView,
        from: &wgpu::TextureView,
        to: &wgpu::TextureView,
        mask: &wgpu::TextureView,
        mode: u32,
        dx: i32,
        dy: i32,
        set: i32,
        set2: i32,
    ) -> Result<wgpu::BindGroup, Diag> {
        let uniform = [
            mode,
            dx as u32,
            dy as u32,
            set.clamp(0, 256) as u32,
            set2.clamp(0, 256) as u32,
            0,
            0,
            0,
        ];
        let buffer = wgpu::util::DeviceExt::create_buffer_init(
            &ctx.device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("yu-backend-wgpu transition anchored params"),
                contents: bytemuck::cast_slice(&uniform),
                usage: wgpu::BufferUsages::UNIFORM,
            },
        );
        let group = ctx.checked(code::TARGET, "transition anchored bind group", || {
            ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("yu-backend-wgpu transition anchored bind group"),
                layout: &self.anchor_transition_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(base),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(from),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(to),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(mask),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: buffer.as_entire_binding(),
                    },
                ],
            })
        })?;
        self.total_bind_groups_created += 1;
        Ok(group)
    }

    pub fn create_composite_bind_group(
        &mut self,
        ctx: &GpuContext,
        lower: &wgpu::TextureView,
        upper: &wgpu::TextureView,
        mode: u32,
        src_layer_alpha: u32,
        dst_layer_alpha: u32,
        dx: i32,
        dy: i32,
    ) -> Result<wgpu::BindGroup, Diag> {
        let uniform = [mode, src_layer_alpha, dst_layer_alpha, dx as u32, dy as u32, 0, 0, 0];
        let buffer = wgpu::util::DeviceExt::create_buffer_init(
            &ctx.device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("yu-backend-wgpu composite uniform"),
                contents: bytemuck::cast_slice(&uniform),
                usage: wgpu::BufferUsages::UNIFORM,
            },
        );
        let group = ctx.checked(code::TARGET, "composite bind group", || {
            ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("yu-backend-wgpu composite bind group"),
                layout: &self.composite_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(lower),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(upper),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: buffer.as_entire_binding(),
                    },
                ],
            })
        })?;
        self.total_bind_groups_created += 1;
        Ok(group)
    }

    pub fn create_layer_merge_bind_group(
        &mut self,
        ctx: &GpuContext,
        lower: &wgpu::TextureView,
        upper: &wgpu::TextureView,
        src_layer_alpha: u32,
        dst_layer_alpha: u32,
        origin: (u32, u32),
        dx: i32,
        dy: i32,
    ) -> Result<wgpu::BindGroup, Diag> {
        let uniform = [
            src_layer_alpha,
            dst_layer_alpha,
            dx as u32,
            dy as u32,
            origin.0,
            origin.1,
            0,
            0,
        ];
        let buffer = wgpu::util::DeviceExt::create_buffer_init(
            &ctx.device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("yu-backend-wgpu merge params"),
                contents: bytemuck::cast_slice(&uniform),
                usage: wgpu::BufferUsages::UNIFORM,
            },
        );
        let group = ctx.checked(code::TARGET, "merge bind group", || {
            ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("yu-backend-wgpu merge bind group"),
                layout: &self.layer_merge_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(lower),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(upper),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: buffer.as_entire_binding(),
                    },
                ],
            })
        })?;
        self.total_bind_groups_created += 1;
        Ok(group)
    }
}
