mod blend;
mod composite;
mod core;
mod paint;
mod scale;
mod transform;

use std::collections::BTreeMap;

use yu_diag::Diag;
use yu_gfx::{BlendMode, FilterMode};

use crate::wgpu::device::{code, GpuContext};
use crate::wgpu::textures::Vertex;
use crate::wgpu::ScaleFilter;

pub const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FilterKind {
    Point = 0,
    Linear = 1,
}

impl FilterKind {
    pub const fn from_mode(mode: FilterMode) -> Self {
        match mode {
            FilterMode::Point => Self::Point,
            FilterMode::Linear | FilterMode::Anisotropic => Self::Linear,
        }
    }
}

pub fn blend_state(mode: BlendMode) -> Option<wgpu::BlendState> {
    pub use wgpu::{BlendComponent, BlendFactor, BlendOperation};

    let color = |src_factor, dst_factor, operation| BlendComponent {
        src_factor,
        dst_factor,
        operation,
    };

    let both = |src_factor, dst_factor, operation| wgpu::BlendState {
        color: color(src_factor, dst_factor, operation),
        alpha: color(src_factor, dst_factor, operation),
    };
    Some(match mode {
        BlendMode::Normal => both(
            BlendFactor::SrcAlpha,
            BlendFactor::OneMinusSrcAlpha,
            BlendOperation::Add,
        ),
        BlendMode::Add => both(BlendFactor::SrcAlpha, BlendFactor::One, BlendOperation::Add),
        BlendMode::Subtract => both(
            BlendFactor::Zero,
            BlendFactor::OneMinusSrc,
            BlendOperation::ReverseSubtract,
        ),
        BlendMode::Multiply => both(BlendFactor::Zero, BlendFactor::Src, BlendOperation::Add),
        BlendMode::Screen => both(
            BlendFactor::OneMinusDst,
            BlendFactor::One,
            BlendOperation::Add,
        ),
        BlendMode::Lighten => both(BlendFactor::One, BlendFactor::One, BlendOperation::Max),
        BlendMode::Darken => both(BlendFactor::One, BlendFactor::One, BlendOperation::Min),
        BlendMode::Exclusion => both(
            BlendFactor::OneMinusDst,
            BlendFactor::OneMinusSrc,
            BlendOperation::Add,
        ),
        _ => return None,
    })
}

pub fn src_mode(mode: BlendMode) -> Option<u32> {
    Some(match mode {
        BlendMode::Normal | BlendMode::Add => 0,
        BlendMode::Subtract | BlendMode::Screen | BlendMode::Lighten | BlendMode::Exclusion => 1,
        BlendMode::Multiply | BlendMode::Darken => 2,
        _ => return None,
    })
}

const SHADER: &str = crate::wgpu::shaders::QUAD;

const PAINT_SHADER: &str = crate::wgpu::shaders::PAINT;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ScaleVariant {
    PsB,

    PsA,
}

impl ScaleVariant {
    pub(crate) const fn from_filter(filter: ScaleFilter) -> Self {
        match filter {
            ScaleFilter::Sharp => Self::PsB,
            ScaleFilter::Bicubic => Self::PsA,
        }
    }

    const fn index(self) -> usize {
        match self {
            Self::PsB => 0,
            Self::PsA => 1,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::PsB => "scale psB",
            Self::PsA => "scale psA",
        }
    }
}

pub struct PipelineCache {
    bind_group_layout: wgpu::BindGroupLayout,
    layout: wgpu::PipelineLayout,
    shader: wgpu::ShaderModule,
    samplers: [wgpu::Sampler; 2],
    pipelines: BTreeMap<(BlendMode, bool), wgpu::RenderPipeline>,
    normal_pixel_pipeline: Option<wgpu::RenderPipeline>,
    bind_groups: BTreeMap<(u64, FilterKind), wgpu::BindGroup>,

    transition_layout: wgpu::BindGroupLayout,
    transition_pipeline_layout: wgpu::PipelineLayout,

    transition_psc_shader: wgpu::ShaderModule,
    transition_psc_pipelines: BTreeMap<BlendMode, wgpu::RenderPipeline>,
    transition_mask_normal_shader: wgpu::ShaderModule,
    transition_mask_normal_pipelines: [Option<wgpu::RenderPipeline>; 2],

    transition_psd_shader: wgpu::ShaderModule,
    transition_psd_pipelines: BTreeMap<BlendMode, wgpu::RenderPipeline>,

    scale_layout: wgpu::BindGroupLayout,
    scale_pipeline_layout: wgpu::PipelineLayout,
    scale_shaders: [wgpu::ShaderModule; 2],
    scale_pipelines: [Option<wgpu::RenderPipeline>; 2],

    scale_groups: BTreeMap<(u64, ScaleVariant, [u32; 4]), wgpu::BindGroup>,

    paint_layout: wgpu::BindGroupLayout,
    paint_pipeline_layout: wgpu::PipelineLayout,
    paint_shader: wgpu::ShaderModule,
    paint_pipelines: [Option<wgpu::RenderPipeline>; 2],

    merge_pipelines: [Option<wgpu::RenderPipeline>; 2],

    lerp_shader: wgpu::ShaderModule,
    lerp_layout: wgpu::BindGroupLayout,
    lerp_pipeline_layout: wgpu::PipelineLayout,
    lerp_pipeline: Option<wgpu::RenderPipeline>,

    layer_merge_shader: wgpu::ShaderModule,
    layer_merge_layout: wgpu::BindGroupLayout,
    layer_merge_pipeline_layout: wgpu::PipelineLayout,
    layer_merge_pipeline: Option<wgpu::RenderPipeline>,

    paint_groups: BTreeMap<(bool, [u32; 4]), wgpu::BindGroup>,

    composite_shader: wgpu::ShaderModule,
    composite_layout: wgpu::BindGroupLayout,
    composite_pipeline_layout: wgpu::PipelineLayout,
    composite_pipeline: Option<wgpu::RenderPipeline>,

    transform_shader: wgpu::ShaderModule,
    transform_layout: wgpu::BindGroupLayout,
    transform_pipeline_layout: wgpu::PipelineLayout,
    transform_pipeline: Option<wgpu::RenderPipeline>,

    resample_shader: wgpu::ShaderModule,
    resample_layout: wgpu::BindGroupLayout,
    resample_pipeline_layout: wgpu::PipelineLayout,
    resample_pipeline: Option<wgpu::RenderPipeline>,

    anchor_transition_shader: wgpu::ShaderModule,
    anchor_transition_layout: wgpu::BindGroupLayout,
    anchor_transition_pipeline_layout: wgpu::PipelineLayout,
    anchor_transition_pipeline: Option<wgpu::RenderPipeline>,
    pub total_pipelines_created: u64,
    pub total_bind_groups_created: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TransitionVariant {
    PsC,
    PsD,
}

impl PipelineCache {}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn texture_entry_unfilterable(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn fullscreen_pipeline(
    ctx: &GpuContext,
    label: &str,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
) -> wgpu::RenderPipeline {
    ctx.device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            multiview_mask: None,
            label: Some(label),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: primitive_state(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: shader,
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
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

fn vertex_state(shader: &wgpu::ShaderModule) -> wgpu::VertexState<'_> {
    wgpu::VertexState {
        module: shader,
        entry_point: Some("vs_main"),
        compilation_options: wgpu::PipelineCompilationOptions::default(),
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
    }
}

fn primitive_state() -> wgpu::PrimitiveState {
    wgpu::PrimitiveState {
        topology: wgpu::PrimitiveTopology::TriangleList,
        strip_index_format: None,
        front_face: wgpu::FrontFace::Ccw,
        cull_mode: None,
        unclipped_depth: false,
        polygon_mode: wgpu::PolygonMode::Fill,
        conservative: false,
    }
}

fn make_sampler(ctx: &GpuContext, kind: FilterKind) -> wgpu::Sampler {
    let filter = match kind {
        FilterKind::Point => wgpu::FilterMode::Nearest,
        FilterKind::Linear => wgpu::FilterMode::Linear,
    };
    ctx.device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("yu-backend-wgpu sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: filter,
        min_filter: filter,

        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        lod_min_clamp: 0.0,
        lod_max_clamp: 0.0,
        compare: None,
        anisotropy_clamp: 1,
        border_color: None,
    })
}
