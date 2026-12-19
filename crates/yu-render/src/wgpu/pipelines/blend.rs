use yu_diag::Diag;

pub struct FadeBindParams<'a> {
    pub values: &'a [f32],
    pub from_id: u64,
    pub mask_id: u64,
}
use yu_gfx::BlendMode;

use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::pipelines::FilterKind;
use crate::wgpu::pipelines::ParamKind;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::pipelines::TARGET_FORMAT;
use crate::wgpu::pipelines::blend_state;
use crate::wgpu::pipelines::create_uniform_buffer;
use crate::wgpu::pipelines::layout::primitive_state;
use crate::wgpu::pipelines::layout::vertex_state;

impl PipelineCache {
    pub fn transition_mask_normal_pipeline(&self, pass: usize) -> Option<&wgpu::RenderPipeline> {
        self.transition_mask_normal_pipelines.get(pass)?.as_ref()
    }

    pub fn ensure_transition_mask_normal_pipeline(&mut self, ctx: &GpuContext, pass: usize) -> Result<bool, Diag> {
        if pass > 1 {
            return Ok(false);
        }
        if self.transition_mask_normal_pipelines[pass].is_some() {
            return Ok(true);
        }
        let (src_factor, dst_factor) = if pass == 0 {
            (wgpu::BlendFactor::Zero, wgpu::BlendFactor::Src)
        } else {
            (wgpu::BlendFactor::One, wgpu::BlendFactor::One)
        };
        let component = wgpu::BlendComponent {
            src_factor,
            dst_factor,
            operation: wgpu::BlendOperation::Add,
        };
        let pipeline = ctx.checked(code::TARGET, "transition mask normal pipeline", || {
            ctx.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                multiview_mask: None,
                label: Some("yu-backend-wgpu transition mask normal"),
                layout: Some(&self.transition_pipeline_layout),
                vertex: vertex_state(&self.transition_mask_normal_shader),
                primitive: primitive_state(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &self.transition_mask_normal_shader,
                    entry_point: Some(if pass == 0 { "fs_main" } else { "fs_add" }),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: TARGET_FORMAT,
                        blend: Some(wgpu::BlendState {
                            color: component,
                            alpha: component,
                        }),
                        write_mask: wgpu::ColorWrites::RED
                            .union(wgpu::ColorWrites::GREEN)
                            .union(wgpu::ColorWrites::BLUE),
                    })],
                }),
                cache: None,
            })
        })?;
        self.transition_mask_normal_pipelines[pass] = Some(pipeline);
        self.total_pipelines_created += 1;
        Ok(true)
    }

    pub fn ensure_psc_pipeline(&mut self, ctx: &GpuContext, mode: BlendMode) -> Result<bool, Diag> {
        if self.transition_psc_pipelines.contains_key(&mode) {
            return Ok(true);
        }
        let Some(blend) = blend_state(mode) else {
            return Ok(false);
        };
        let shader = &self.transition_psc_shader;
        let label = format!("yu-backend-wgpu transition psC {}", mode.name());
        let pipeline = ctx.checked(code::TARGET, "transition pipeline", || {
            ctx.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                multiview_mask: None,
                label: Some(&label),
                layout: Some(&self.transition_pipeline_layout),
                vertex: vertex_state(shader),
                primitive: primitive_state(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some("fs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: TARGET_FORMAT,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                cache: None,
            })
        })?;
        self.transition_psc_pipelines.insert(mode, pipeline);
        self.total_pipelines_created += 1;
        Ok(true)
    }

    pub fn psc_pipeline(&self, mode: BlendMode) -> Option<&wgpu::RenderPipeline> {
        self.transition_psc_pipelines.get(&mode)
    }

    pub fn create_transition_bind_group(
        &mut self,
        ctx: &GpuContext,
        from: &wgpu::TextureView,
        mask: &wgpu::TextureView,
        filter: FilterKind,
        fade: crate::wgpu::pipelines::FadeBindParams<'_>,
    ) -> Result<wgpu::BindGroup, Diag> {
        let mut words = [0u32; 12];
        for (slot, val) in words.iter_mut().zip(fade.values.iter()) {
            *slot = val.to_bits();
        }
        let ids = [fade.from_id, fade.mask_id, 0, 0];
        if let Some(hit) = self.param_groups.get(ParamKind::Fade, filter as u64, ids, words) {
            return Ok(hit);
        }
        let fade_buffer = create_uniform_buffer(ctx, "yu-backend-wgpu transition fade", &words);
        let group = ctx.checked(code::TARGET, "transition bind group", || {
            ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("yu-backend-wgpu transition bind group"),
                layout: &self.transition_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(from),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.samplers[filter as usize]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(mask),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&self.samplers[filter as usize]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: fade_buffer.as_entire_binding(),
                    },
                ],
            })
        })?;
        self.param_groups
            .insert(ParamKind::Fade, filter as u64, ids, words, group.clone());
        self.total_bind_groups_created += 1;
        Ok(group)
    }

    pub fn ensure_lerp_pipeline(&mut self, ctx: &GpuContext) -> Result<(), Diag> {
        if self.lerp_pipeline.is_some() {
            return Ok(());
        }
        let pipeline = ctx.checked(code::TARGET, "lerp pipeline", || {
            ctx.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                multiview_mask: None,
                label: Some("yu-backend-wgpu lerp"),
                layout: Some(&self.lerp_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &self.lerp_shader,
                    entry_point: Some("vs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                primitive: primitive_state(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &self.lerp_shader,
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
        self.lerp_pipeline = Some(pipeline);
        self.total_pipelines_created += 1;
        Ok(())
    }

    pub fn lerp_pipeline(&self) -> Option<&wgpu::RenderPipeline> {
        self.lerp_pipeline.as_ref()
    }

    pub fn create_lerp_bind_group(
        &mut self,
        ctx: &GpuContext,
        from: &wgpu::TextureView,
        to: &wgpu::TextureView,
        dims: (u32, u32),
        ids: [u64; 2],
    ) -> Result<wgpu::BindGroup, Diag> {
        let (f, output_width) = dims;
        let mut words = [0u32; 12];
        words[0] = f;
        words[1] = output_width;
        let ids = [ids[0], ids[1], 0, 0];
        if let Some(hit) = self.param_groups.get(ParamKind::Lerp, 0, ids, words) {
            return Ok(hit);
        }
        let buffer = create_uniform_buffer(ctx, "yu-backend-wgpu lerp f", &words);
        let group = ctx.checked(code::TARGET, "lerp bind group", || {
            ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("yu-backend-wgpu lerp bind group"),
                layout: &self.lerp_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(from),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(to),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: buffer.as_entire_binding(),
                    },
                ],
            })
        })?;
        self.param_groups.insert(ParamKind::Lerp, 0, ids, words, group.clone());
        self.total_bind_groups_created += 1;
        Ok(group)
    }
}
