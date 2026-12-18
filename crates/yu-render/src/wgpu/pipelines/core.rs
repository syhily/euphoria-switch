use super::*;
impl PipelineCache {
    pub fn prewarm(&mut self, ctx: &GpuContext) {
        let mut failures = 0u32;
        macro_rules! warm {
            ($call:expr) => {
                if $call.is_err() {
                    failures += 1;
                }
            };
        }
        warm!(self.ensure_lerp_pipeline(ctx));
        warm!(self.ensure_resample_pipeline(ctx));
        warm!(self.ensure_layer_merge_pipeline(ctx));
        warm!(self.ensure_composite_pipeline(ctx));
        warm!(self.ensure_anchor_transition_pipeline(ctx));
        warm!(self.ensure_transform_pipeline(ctx));
        warm!(self.ensure_scale_pipeline(ctx, ScaleFilter::Sharp));
        warm!(self.ensure_scale_pipeline(ctx, ScaleFilter::Bicubic));
        warm!(self.ensure_paint_pipeline(ctx, false));
        warm!(self.ensure_paint_pipeline(ctx, true));
        warm!(self.ensure_merge_pipeline(ctx, false));
        warm!(self.ensure_merge_pipeline(ctx, true));

        warm!(self.ensure_psc_pipeline(ctx, BlendMode::Normal));
        warm!(self.ensure_psd_pipeline(ctx, BlendMode::Normal));
        if failures > 0 {
            log::debug!(
                target: "yu-render",
                "[pipeline] prewarm has {failures} failures (retried on first use with the usual diagnostics)"
            );
        }
    }

    pub fn new(ctx: &GpuContext) -> Result<Self, Diag> {
        let shader = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("yu-backend-wgpu quad"),
                source: wgpu::ShaderSource::Wgsl(SHADER.into()),
            });
        let bind_group_layout =
            ctx.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("yu-backend-wgpu texture+sampler"),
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
        let layout = ctx
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("yu-backend-wgpu layout"),
                bind_group_layouts: &[Some(&bind_group_layout)],
                immediate_size: 0,
            });
        let transition_psc_shader = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("yu-backend-wgpu transition psC"),
                source: wgpu::ShaderSource::Wgsl(crate::wgpu::shaders::TRANSITION_PSC.into()),
            });
        let transition_psd_shader = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("yu-backend-wgpu transition psD"),
                source: wgpu::ShaderSource::Wgsl(crate::wgpu::shaders::TRANSITION_PSD.into()),
            });
        let transition_mask_normal_shader =
            ctx.device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("yu-backend-wgpu transition mask normal"),
                    source: wgpu::ShaderSource::Wgsl(
                        crate::wgpu::shaders::TRANSITION_MASK_NORMAL.into(),
                    ),
                });
        let transition_layout =
            ctx.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("yu-backend-wgpu transition layout"),
                    entries: &[
                        texture_entry(0),
                        sampler_entry(1),
                        texture_entry(2),
                        sampler_entry(3),
                        wgpu::BindGroupLayoutEntry {
                            binding: 4,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                    ],
                });
        let transition_pipeline_layout =
            ctx.device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("yu-backend-wgpu transition pipeline layout"),
                    bind_group_layouts: &[Some(&transition_layout)],
                    immediate_size: 0,
                });
        let paint_shader = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("yu-backend-wgpu paint"),
                source: wgpu::ShaderSource::Wgsl(PAINT_SHADER.into()),
            });
        let paint_layout = ctx
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("yu-backend-wgpu paint layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });
        let paint_pipeline_layout =
            ctx.device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("yu-backend-wgpu paint pipeline layout"),
                    bind_group_layouts: &[Some(&paint_layout)],
                    immediate_size: 0,
                });

        let lerp_shader = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("yu-backend-wgpu lerp"),
                source: wgpu::ShaderSource::Wgsl(crate::wgpu::shaders::LERP.into()),
            });
        let lerp_layout = ctx
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("yu-backend-wgpu lerp layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        let lerp_pipeline_layout =
            ctx.device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("yu-backend-wgpu lerp pipeline layout"),
                    bind_group_layouts: &[Some(&lerp_layout)],
                    immediate_size: 0,
                });

        let layer_merge_shader = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("yu-backend-wgpu merge"),
                source: wgpu::ShaderSource::Wgsl(crate::wgpu::shaders::MERGE.into()),
            });
        let layer_merge_layout =
            ctx.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("yu-backend-wgpu merge layout"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 2,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                    ],
                });
        let layer_merge_pipeline_layout =
            ctx.device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("yu-backend-wgpu merge pipeline layout"),
                    bind_group_layouts: &[Some(&layer_merge_layout)],
                    immediate_size: 0,
                });

        let composite_shader = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("yu-backend-wgpu composite"),
                source: wgpu::ShaderSource::Wgsl(crate::wgpu::shaders::COMPOSITE.into()),
            });
        let composite_layout =
            ctx.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("yu-backend-wgpu composite layout"),
                    entries: &[
                        texture_entry_unfilterable(0),
                        texture_entry_unfilterable(1),
                        wgpu::BindGroupLayoutEntry {
                            binding: 2,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                    ],
                });
        let composite_pipeline_layout =
            ctx.device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("yu-backend-wgpu composite pipeline layout"),
                    bind_group_layouts: &[Some(&composite_layout)],
                    immediate_size: 0,
                });

        let transform_shader = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("yu-backend-wgpu transform"),
                source: wgpu::ShaderSource::Wgsl(crate::wgpu::shaders::TRANSFORM.into()),
            });
        let transform_layout =
            ctx.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("yu-backend-wgpu transform layout"),
                    entries: &[
                        texture_entry_unfilterable(0),
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                    ],
                });
        let transform_pipeline_layout =
            ctx.device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("yu-backend-wgpu transform pipeline layout"),
                    bind_group_layouts: &[Some(&transform_layout)],
                    immediate_size: 0,
                });
        let resample_shader = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("yu-backend-wgpu resample"),
                source: wgpu::ShaderSource::Wgsl(crate::wgpu::shaders::RESAMPLE.into()),
            });
        let resample_layout =
            ctx.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("yu-backend-wgpu resample layout"),
                    entries: &[
                        texture_entry_unfilterable(0),
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                    ],
                });
        let resample_pipeline_layout =
            ctx.device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("yu-backend-wgpu resample pipeline layout"),
                    bind_group_layouts: &[Some(&resample_layout)],
                    immediate_size: 0,
                });
        let transition_anchor_shader =
            ctx.device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("yu-backend-wgpu transition anchored"),
                    source: wgpu::ShaderSource::Wgsl(crate::wgpu::shaders::TRANSITION.into()),
                });
        let transition_anchor_layout =
            ctx.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("yu-backend-wgpu transition anchored layout"),
                    entries: &[
                        texture_entry_unfilterable(0),
                        texture_entry_unfilterable(1),
                        texture_entry_unfilterable(2),
                        texture_entry_unfilterable(3),
                        wgpu::BindGroupLayoutEntry {
                            binding: 4,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                    ],
                });
        let transition_anchor_pipeline_layout =
            ctx.device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("yu-backend-wgpu transition anchored pipeline layout"),
                    bind_group_layouts: &[Some(&transition_anchor_layout)],
                    immediate_size: 0,
                });
        let samplers = [
            make_sampler(ctx, FilterKind::Point),
            make_sampler(ctx, FilterKind::Linear),
        ];
        let scale_psb_shader = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("yu-backend-wgpu scale psB"),
                source: wgpu::ShaderSource::Wgsl(crate::wgpu::shaders::SCALE_PSB.into()),
            });
        let scale_psa_shader = ctx
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("yu-backend-wgpu scale psA"),
                source: wgpu::ShaderSource::Wgsl(crate::wgpu::shaders::SCALE_PSA.into()),
            });
        let scale_layout = ctx
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("yu-backend-wgpu scale layout"),
                entries: &[
                    texture_entry(0),
                    sampler_entry(1),
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        let scale_pipeline_layout =
            ctx.device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("yu-backend-wgpu scale pipeline layout"),
                    bind_group_layouts: &[Some(&scale_layout)],
                    immediate_size: 0,
                });
        Ok(Self {
            bind_group_layout,
            layout,
            shader,
            samplers,
            pipelines: BTreeMap::new(),
            normal_pixel_pipeline: None,
            bind_groups: BTreeMap::new(),
            transition_layout,
            transition_pipeline_layout,
            transition_psc_shader,
            transition_psc_pipelines: BTreeMap::new(),
            transition_mask_normal_shader,
            transition_mask_normal_pipelines: [None, None],
            transition_psd_shader,
            transition_psd_pipelines: BTreeMap::new(),
            scale_layout,
            scale_pipeline_layout,
            scale_shaders: [scale_psb_shader, scale_psa_shader],
            scale_pipelines: [None, None],
            scale_groups: BTreeMap::new(),
            paint_layout,
            paint_pipeline_layout,
            paint_shader,
            paint_pipelines: [None, None],
            merge_pipelines: [None, None],
            lerp_shader,
            lerp_layout,
            lerp_pipeline_layout,
            lerp_pipeline: None,
            layer_merge_shader,
            layer_merge_layout,
            layer_merge_pipeline_layout,
            layer_merge_pipeline: None,
            composite_shader,
            composite_layout,
            composite_pipeline_layout,
            composite_pipeline: None,
            transform_shader,
            transform_layout,
            transform_pipeline_layout,
            transform_pipeline: None,
            resample_shader,
            resample_layout,
            resample_pipeline_layout,
            resample_pipeline: None,
            anchor_transition_shader: transition_anchor_shader,
            anchor_transition_layout: transition_anchor_layout,
            anchor_transition_pipeline_layout: transition_anchor_pipeline_layout,
            anchor_transition_pipeline: None,
            paint_groups: BTreeMap::new(),
            total_pipelines_created: 0,
            total_bind_groups_created: 0,
        })
    }

    pub fn pipelines(&self) -> usize {
        self.pipelines.len()
    }

    pub fn bind_groups(&self) -> usize {
        self.bind_groups.len()
    }

    pub fn pipeline(&self, mode: BlendMode, opaque_tex: bool) -> Option<&wgpu::RenderPipeline> {
        self.pipelines.get(&(mode, opaque_tex))
    }

    pub fn bind_group(&self, texture_id: u64, filter: FilterKind) -> Option<&wgpu::BindGroup> {
        self.bind_groups.get(&(texture_id, filter))
    }

    pub fn normal_pixel_pipeline(&self) -> Option<&wgpu::RenderPipeline> {
        self.normal_pixel_pipeline.as_ref()
    }

    pub fn ensure_normal_pixel_pipeline(&mut self, ctx: &GpuContext) -> Result<bool, Diag> {
        self.ensure_pipeline_inner(ctx, BlendMode::Normal, false, Some(3))
    }

    pub fn ensure_pipeline(
        &mut self,
        ctx: &GpuContext,
        mode: BlendMode,
        opaque_tex: bool,
    ) -> Result<bool, Diag> {
        self.ensure_pipeline_inner(ctx, mode, opaque_tex, None)
    }

    pub(crate) fn ensure_pipeline_inner(
        &mut self,
        ctx: &GpuContext,
        mode: BlendMode,
        opaque_tex: bool,
        src_override: Option<u32>,
    ) -> Result<bool, Diag> {
        if src_override.is_some() {
            if self.normal_pixel_pipeline.is_some() {
                return Ok(true);
            }
        } else if self.pipelines.contains_key(&(mode, opaque_tex)) {
            return Ok(true);
        }
        let blend = if src_override.is_some() {
            let component = wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            };
            wgpu::BlendState {
                color: component,
                alpha: component,
            }
        } else {
            let Some(blend) = blend_state(mode) else {
                return Ok(false);
            };
            blend
        };
        let Some(src_mode) = src_override.or_else(|| src_mode(mode)) else {
            return Ok(false);
        };
        let constants = [
            ("SRC_MODE", f64::from(src_mode)),
            ("OPAQUE_TEX", if opaque_tex { 1.0 } else { 0.0 }),
        ];
        let label = if opaque_tex {
            format!("yu-backend-wgpu group-opaque blend {}", mode.name())
        } else {
            format!("yu-backend-wgpu blend {}", mode.name())
        };
        let pipeline = ctx.checked(code::TARGET, "render pipeline", || {
            ctx.device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    multiview_mask: None,
                    label: Some(&label),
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
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        strip_index_format: None,
                        front_face: wgpu::FrontFace::Ccw,
                        cull_mode: None,
                        unclipped_depth: false,
                        polygon_mode: wgpu::PolygonMode::Fill,
                        conservative: false,
                    },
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
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    cache: None,
                })
        })?;
        if src_override.is_some() {
            self.normal_pixel_pipeline = Some(pipeline);
        } else {
            self.pipelines.insert((mode, opaque_tex), pipeline);
        }
        self.total_pipelines_created += 1;
        Ok(true)
    }

    pub fn forget_texture(&mut self, texture_id: u64) {
        self.bind_groups.retain(|(id, _), _| *id != texture_id);
        self.scale_groups.retain(|(id, _, _), _| *id != texture_id);
    }

    pub fn retain_textures(&mut self, live: &std::collections::BTreeSet<u64>) {
        self.bind_groups.retain(|(id, _), _| live.contains(id));
        self.scale_groups.retain(|(id, _, _), _| live.contains(id));
    }

    pub fn bind_group_count(&self) -> usize {
        self.bind_groups.len()
    }

    pub fn clear_runtime_groups(&mut self) {
        self.bind_groups.clear();
        self.scale_groups.clear();
        self.paint_groups.clear();
    }
}
