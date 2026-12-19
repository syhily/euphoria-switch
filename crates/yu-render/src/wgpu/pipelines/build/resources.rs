mod paint_families;
use paint_families::CompositeResources;
use paint_families::LayerMergeResources;
use paint_families::LerpResources;
use paint_families::PaintResources;
use paint_families::build_composite;
use paint_families::build_layer_merge;
use paint_families::build_lerp;
use paint_families::build_paint;

use crate::wgpu::device::GpuContext;
use crate::wgpu::pipelines::FilterKind;
use crate::wgpu::pipelines::SHADER;
use crate::wgpu::pipelines::layout::make_sampler;
use crate::wgpu::pipelines::layout::sampler_entry;
use crate::wgpu::pipelines::layout::texture_entry;
use crate::wgpu::pipelines::layout::texture_entry_unfilterable;
pub(super) struct PipelineResources {
    pub shader: wgpu::ShaderModule,
    pub bind_group_layout: wgpu::BindGroupLayout,
    pub layout: wgpu::PipelineLayout,
    pub transition_psc_shader: wgpu::ShaderModule,
    pub transition_psd_shader: wgpu::ShaderModule,
    pub transition_mask_normal_shader: wgpu::ShaderModule,
    pub transition_layout: wgpu::BindGroupLayout,
    pub transition_pipeline_layout: wgpu::PipelineLayout,
    pub paint_shader: wgpu::ShaderModule,
    pub paint_layout: wgpu::BindGroupLayout,
    pub paint_pipeline_layout: wgpu::PipelineLayout,
    pub lerp_shader: wgpu::ShaderModule,
    pub lerp_layout: wgpu::BindGroupLayout,
    pub lerp_pipeline_layout: wgpu::PipelineLayout,
    pub layer_merge_shader: wgpu::ShaderModule,
    pub layer_merge_layout: wgpu::BindGroupLayout,
    pub layer_merge_pipeline_layout: wgpu::PipelineLayout,
    pub composite_shader: wgpu::ShaderModule,
    pub composite_layout: wgpu::BindGroupLayout,
    pub composite_pipeline_layout: wgpu::PipelineLayout,
    pub transform_shader: wgpu::ShaderModule,
    pub transform_layout: wgpu::BindGroupLayout,
    pub transform_pipeline_layout: wgpu::PipelineLayout,
    pub resample_shader: wgpu::ShaderModule,
    pub resample_layout: wgpu::BindGroupLayout,
    pub resample_pipeline_layout: wgpu::PipelineLayout,
    pub transition_anchor_shader: wgpu::ShaderModule,
    pub transition_anchor_layout: wgpu::BindGroupLayout,
    pub transition_anchor_pipeline_layout: wgpu::PipelineLayout,
    pub samplers: [wgpu::Sampler; 2],
    pub scale_psb_shader: wgpu::ShaderModule,
    pub scale_psa_shader: wgpu::ShaderModule,
    pub scale_layout: wgpu::BindGroupLayout,
    pub scale_pipeline_layout: wgpu::PipelineLayout,
}
impl PipelineResources {
    pub(super) fn build(ctx: &GpuContext) -> Self {
        let PaintResources {
            paint_shader,
            paint_layout,
            paint_pipeline_layout,
        } = build_paint(ctx);
        let LerpResources {
            lerp_shader,
            lerp_layout,
            lerp_pipeline_layout,
        } = build_lerp(ctx);
        let LayerMergeResources {
            layer_merge_shader,
            layer_merge_layout,
            layer_merge_pipeline_layout,
        } = build_layer_merge(ctx);
        let CompositeResources {
            composite_shader,
            composite_layout,
            composite_pipeline_layout,
        } = build_composite(ctx);
        let shader = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("yu-backend-wgpu quad"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let bind_group_layout = ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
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
        let layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("yu-backend-wgpu layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let transition_psc_shader = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("yu-backend-wgpu transition psC"),
            source: wgpu::ShaderSource::Wgsl(crate::wgpu::shaders::TRANSITION_PSC.into()),
        });
        let transition_psd_shader = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("yu-backend-wgpu transition psD"),
            source: wgpu::ShaderSource::Wgsl(crate::wgpu::shaders::TRANSITION_PSD.into()),
        });
        let transition_mask_normal_shader = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("yu-backend-wgpu transition mask normal"),
            source: wgpu::ShaderSource::Wgsl(crate::wgpu::shaders::TRANSITION_MASK_NORMAL.into()),
        });
        let transition_layout = ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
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
        let transition_pipeline_layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("yu-backend-wgpu transition pipeline layout"),
            bind_group_layouts: &[Some(&transition_layout)],
            immediate_size: 0,
        });
        let transform_shader = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("yu-backend-wgpu transform"),
            source: wgpu::ShaderSource::Wgsl(crate::wgpu::shaders::TRANSFORM.into()),
        });
        let transform_layout = ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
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
        let transform_pipeline_layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("yu-backend-wgpu transform pipeline layout"),
            bind_group_layouts: &[Some(&transform_layout)],
            immediate_size: 0,
        });
        let resample_shader = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("yu-backend-wgpu resample"),
            source: wgpu::ShaderSource::Wgsl(crate::wgpu::shaders::RESAMPLE.into()),
        });
        let resample_layout = ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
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
        let resample_pipeline_layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("yu-backend-wgpu resample pipeline layout"),
            bind_group_layouts: &[Some(&resample_layout)],
            immediate_size: 0,
        });
        let transition_anchor_shader = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("yu-backend-wgpu transition anchored"),
            source: wgpu::ShaderSource::Wgsl(crate::wgpu::shaders::TRANSITION.into()),
        });
        let transition_anchor_layout = ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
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
        let transition_anchor_pipeline_layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("yu-backend-wgpu transition anchored pipeline layout"),
            bind_group_layouts: &[Some(&transition_anchor_layout)],
            immediate_size: 0,
        });
        let samplers = [
            make_sampler(ctx, FilterKind::Point),
            make_sampler(ctx, FilterKind::Linear),
        ];
        let scale_psb_shader = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("yu-backend-wgpu scale psB"),
            source: wgpu::ShaderSource::Wgsl(crate::wgpu::shaders::SCALE_PSB.into()),
        });
        let scale_psa_shader = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("yu-backend-wgpu scale psA"),
            source: wgpu::ShaderSource::Wgsl(crate::wgpu::shaders::SCALE_PSA.into()),
        });
        let scale_layout = ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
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
        let scale_pipeline_layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("yu-backend-wgpu scale pipeline layout"),
            bind_group_layouts: &[Some(&scale_layout)],
            immediate_size: 0,
        });
        Self {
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
        }
    }
}
