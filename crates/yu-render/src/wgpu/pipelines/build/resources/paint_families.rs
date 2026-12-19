use crate::wgpu::device::GpuContext;
use crate::wgpu::pipelines::PAINT_SHADER;
use crate::wgpu::pipelines::layout::texture_entry_unfilterable;
pub(super) struct PaintResources {
    pub paint_shader: wgpu::ShaderModule,
    pub paint_layout: wgpu::BindGroupLayout,
    pub paint_pipeline_layout: wgpu::PipelineLayout,
}
pub(super) fn build_paint(ctx: &GpuContext) -> PaintResources {
    let paint_shader = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("yu-backend-wgpu paint"),
        source: wgpu::ShaderSource::Wgsl(PAINT_SHADER.into()),
    });
    let paint_layout = ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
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
    let paint_pipeline_layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("yu-backend-wgpu paint pipeline layout"),
        bind_group_layouts: &[Some(&paint_layout)],
        immediate_size: 0,
    });
    PaintResources {
        paint_shader,
        paint_layout,
        paint_pipeline_layout,
    }
}
pub(super) struct LerpResources {
    pub lerp_shader: wgpu::ShaderModule,
    pub lerp_layout: wgpu::BindGroupLayout,
    pub lerp_pipeline_layout: wgpu::PipelineLayout,
}
pub(super) fn build_lerp(ctx: &GpuContext) -> LerpResources {
    let lerp_shader = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("yu-backend-wgpu lerp"),
        source: wgpu::ShaderSource::Wgsl(crate::wgpu::shaders::LERP.into()),
    });
    let lerp_layout = ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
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
    let lerp_pipeline_layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("yu-backend-wgpu lerp pipeline layout"),
        bind_group_layouts: &[Some(&lerp_layout)],
        immediate_size: 0,
    });
    LerpResources {
        lerp_shader,
        lerp_layout,
        lerp_pipeline_layout,
    }
}
pub(super) struct LayerMergeResources {
    pub layer_merge_shader: wgpu::ShaderModule,
    pub layer_merge_layout: wgpu::BindGroupLayout,
    pub layer_merge_pipeline_layout: wgpu::PipelineLayout,
}
pub(super) fn build_layer_merge(ctx: &GpuContext) -> LayerMergeResources {
    let layer_merge_shader = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("yu-backend-wgpu merge"),
        source: wgpu::ShaderSource::Wgsl(crate::wgpu::shaders::MERGE.into()),
    });
    let layer_merge_layout = ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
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
    let layer_merge_pipeline_layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("yu-backend-wgpu merge pipeline layout"),
        bind_group_layouts: &[Some(&layer_merge_layout)],
        immediate_size: 0,
    });
    LayerMergeResources {
        layer_merge_shader,
        layer_merge_layout,
        layer_merge_pipeline_layout,
    }
}
pub(super) struct CompositeResources {
    pub composite_shader: wgpu::ShaderModule,
    pub composite_layout: wgpu::BindGroupLayout,
    pub composite_pipeline_layout: wgpu::PipelineLayout,
}
pub(super) fn build_composite(ctx: &GpuContext) -> CompositeResources {
    let composite_shader = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("yu-backend-wgpu composite"),
        source: wgpu::ShaderSource::Wgsl(crate::wgpu::shaders::COMPOSITE.into()),
    });
    let composite_layout = ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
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
    let composite_pipeline_layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("yu-backend-wgpu composite pipeline layout"),
        bind_group_layouts: &[Some(&composite_layout)],
        immediate_size: 0,
    });
    CompositeResources {
        composite_shader,
        composite_layout,
        composite_pipeline_layout,
    }
}
