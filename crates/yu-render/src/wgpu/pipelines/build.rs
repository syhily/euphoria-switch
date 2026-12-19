mod resources;
use std::collections::BTreeMap;

use resources::PipelineResources;
use yu_diag::Diag;
use yu_gfx::BlendMode;

use crate::wgpu::ScaleFilter;
use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::pipelines::TARGET_FORMAT;
use crate::wgpu::pipelines::blend_state;
use crate::wgpu::pipelines::src_mode;
use crate::wgpu::textures::Vertex;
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
                target : "yu-render",
                "[pipeline] prewarm has {failures} failures (retried on first use with the usual diagnostics)"
            );
        }
    }
    pub fn new(ctx: &GpuContext) -> Result<Self, Diag> {
        let PipelineResources {
            shader,
            bind_group_layout,
            layout,
            transition_psc_shader,
            transition_psd_shader,
            transition_mask_normal_shader,
            transition_layout,
            transition_pipeline_layout,
            paint_shader,
            paint_layout,
            paint_pipeline_layout,
            lerp_shader,
            lerp_layout,
            lerp_pipeline_layout,
            layer_merge_shader,
            layer_merge_layout,
            layer_merge_pipeline_layout,
            composite_shader,
            composite_layout,
            composite_pipeline_layout,
            transform_shader,
            transform_layout,
            transform_pipeline_layout,
            resample_shader,
            resample_layout,
            resample_pipeline_layout,
            transition_anchor_shader,
            transition_anchor_layout,
            transition_anchor_pipeline_layout,
            samplers,
            scale_psb_shader,
            scale_psa_shader,
            scale_layout,
            scale_pipeline_layout,
        } = PipelineResources::build(ctx);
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
            ctx.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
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
}
