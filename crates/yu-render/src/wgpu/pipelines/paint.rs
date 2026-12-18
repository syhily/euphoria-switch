use super::*;

impl PipelineCache {
    pub fn ensure_paint_pipeline(
        &mut self,
        ctx: &GpuContext,
        alpha_only: bool,
    ) -> Result<(), Diag> {
        let index = usize::from(alpha_only);
        if self.paint_pipelines[index].is_some() {
            return Ok(());
        }
        let label = if alpha_only {
            "yu-backend-wgpu paint alpha"
        } else {
            "yu-backend-wgpu paint rgba"
        };
        let pipeline = ctx.checked(code::TARGET, "snapshot fill pipeline", || {
            ctx.device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    multiview_mask: None,
                    label: Some(label),
                    layout: Some(&self.paint_pipeline_layout),
                    vertex: vertex_state(&self.paint_shader),
                    primitive: primitive_state(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &self.paint_shader,
                        entry_point: Some("fs_main"),
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: TARGET_FORMAT,
                            blend: None,
                            write_mask: if alpha_only {
                                wgpu::ColorWrites::ALPHA
                            } else {
                                wgpu::ColorWrites::ALL
                            },
                        })],
                    }),
                    cache: None,
                })
        })?;
        self.paint_pipelines[index] = Some(pipeline);
        self.total_pipelines_created += 1;
        Ok(())
    }

    pub fn ensure_merge_pipeline(
        &mut self,
        ctx: &GpuContext,
        write_alpha: bool,
    ) -> Result<(), Diag> {
        let index = usize::from(write_alpha);
        if self.merge_pipelines[index].is_some() {
            return Ok(());
        }
        let Some(mut blend) = blend_state(BlendMode::Normal) else {
            return Ok(());
        };
        let Some(src_mode) = src_mode(BlendMode::Normal) else {
            return Ok(());
        };

        if !write_alpha {
            blend.alpha = wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::Zero,
                operation: wgpu::BlendOperation::Add,
            };
        }
        let constants = [("SRC_MODE", f64::from(src_mode))];
        let label = if write_alpha {
            "yu-backend-wgpu merge2"
        } else {
            "yu-backend-wgpu merge"
        };
        let pipeline = ctx.checked(code::TARGET, "MERGE composite pipeline", || {
            ctx.device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    multiview_mask: None,
                    label: Some(label),
                    layout: Some(&self.layout),
                    vertex: wgpu::VertexState {
                        module: &self.shader,
                        entry_point: Some("vs_main"),
                        compilation_options: wgpu::PipelineCompilationOptions {
                            constants: &constants,
                            ..Default::default()
                        },
                        buffers: &[Some(wgpu::VertexBufferLayout {
                            array_stride: Vertex::SIZE,
                            step_mode: wgpu::VertexStepMode::Vertex,
                            attributes: &[
                                wgpu::VertexAttribute {
                                    format: wgpu::VertexFormat::Float32x2,
                                    offset: 0,
                                    shader_location: 0,
                                },
                                wgpu::VertexAttribute {
                                    format: wgpu::VertexFormat::Float32x2,
                                    offset: 8,
                                    shader_location: 1,
                                },
                                wgpu::VertexAttribute {
                                    format: wgpu::VertexFormat::Float32,
                                    offset: 16,
                                    shader_location: 2,
                                },
                            ],
                        })],
                    },
                    primitive: primitive_state(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &self.shader,
                        entry_point: Some("fs_main"),
                        compilation_options: wgpu::PipelineCompilationOptions {
                            constants: &constants,
                            ..Default::default()
                        },
                        targets: &[Some(wgpu::ColorTargetState {
                            format: TARGET_FORMAT,
                            blend: Some(blend),
                            write_mask: if write_alpha {
                                wgpu::ColorWrites::ALL
                            } else {
                                wgpu::ColorWrites::COLOR
                            },
                        })],
                    }),
                    cache: None,
                })
        })?;
        self.merge_pipelines[index] = Some(pipeline);
        self.total_pipelines_created += 1;
        Ok(())
    }

    pub fn merge_pipeline(&self, write_alpha: bool) -> Option<&wgpu::RenderPipeline> {
        self.merge_pipelines[usize::from(write_alpha)].as_ref()
    }

    pub fn paint_pipeline(&self, alpha_only: bool) -> Option<&wgpu::RenderPipeline> {
        self.paint_pipelines[usize::from(alpha_only)].as_ref()
    }

    pub fn ensure_paint_bind_group(
        &mut self,
        ctx: &GpuContext,
        alpha_only: bool,
        color: [f32; 4],
    ) -> Result<(), Diag> {
        let key = (alpha_only, color.map(f32::to_bits));
        if self.paint_groups.contains_key(&key) {
            return Ok(());
        }

        if self.paint_groups.len() >= 512 {
            self.paint_groups.clear();
        }
        let uniform = wgpu::util::DeviceExt::create_buffer_init(
            &ctx.device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("yu-backend-wgpu paint color"),
                contents: bytemuck::cast_slice(&color),
                usage: wgpu::BufferUsages::UNIFORM,
            },
        );
        let group = ctx.checked(code::TARGET, "fill bind group", || {
            ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("yu-backend-wgpu paint bind group"),
                layout: &self.paint_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                }],
            })
        })?;
        self.paint_groups.insert(key, group);
        self.total_bind_groups_created += 1;
        Ok(())
    }

    pub fn paint_bind_group(&self, alpha_only: bool, color: [u32; 4]) -> Option<&wgpu::BindGroup> {
        self.paint_groups.get(&(alpha_only, color))
    }

    pub fn ensure_bind_group(
        &mut self,
        ctx: &GpuContext,
        texture_id: u64,
        view: &wgpu::TextureView,
        filter: FilterKind,
    ) -> Result<(), Diag> {
        let key = (texture_id, filter);
        if self.bind_groups.contains_key(&key) {
            return Ok(());
        }
        let bind_group = ctx.checked(code::TARGET, "bind group", || {
            ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("yu-backend-wgpu bind group"),
                layout: &self.bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.samplers[filter as usize]),
                    },
                ],
            })
        })?;
        self.bind_groups.insert(key, bind_group);
        self.total_bind_groups_created += 1;
        Ok(())
    }
}
