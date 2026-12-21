use crate::wgpu::device::GpuContext;
use crate::wgpu::pipelines::PAINT_SHADER;

pub(super) struct PaintResources {
    pub paint_shader: wgpu::ShaderModule,
    pub paint_layout: wgpu::BindGroupLayout,
    pub paint_pipeline_layout: wgpu::PipelineLayout,
}
pub(super) fn build_paint(ctx: &GpuContext) -> PaintResources {
    let paint_shader = ctx.create_shader_module("yu-backend-wgpu paint", PAINT_SHADER);
    let paint_layout = crate::wgpu::layout_entries::create_layout(
        &ctx.device,
        "yu-backend-wgpu paint layout",
        &crate::wgpu::layout_entries::paint_entries(),
    );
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
    let lerp_shader = ctx.create_shader_module("yu-backend-wgpu lerp", crate::wgpu::shaders::LERP);
    let lerp_layout = crate::wgpu::layout_entries::create_layout(
        &ctx.device,
        "yu-backend-wgpu lerp layout",
        &crate::wgpu::layout_entries::lerp_entries(),
    );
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
    let layer_merge_shader = ctx.create_shader_module("yu-backend-wgpu merge", crate::wgpu::shaders::MERGE);
    let layer_merge_layout = crate::wgpu::layout_entries::create_layout(
        &ctx.device,
        "yu-backend-wgpu merge layout",
        &crate::wgpu::layout_entries::layer_merge_entries(),
    );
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
    let composite_shader = ctx.create_shader_module("yu-backend-wgpu composite", crate::wgpu::shaders::COMPOSITE);
    let composite_layout = crate::wgpu::layout_entries::create_layout(
        &ctx.device,
        "yu-backend-wgpu composite layout",
        &crate::wgpu::layout_entries::composite_entries(),
    );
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
