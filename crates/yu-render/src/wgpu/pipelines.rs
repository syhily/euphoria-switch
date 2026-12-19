mod layout;
use layout::*;
mod blend;
mod build;
mod cache;
mod composite;
mod paint;
mod scale;
mod transform;

use std::collections::BTreeMap;

use yu_diag::Diag;
use yu_gfx::BlendMode;
use yu_gfx::FilterMode;

use crate::wgpu::ScaleFilter;
use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::textures::Vertex;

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
    pub use wgpu::BlendComponent;
    pub use wgpu::BlendFactor;
    pub use wgpu::BlendOperation;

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
        BlendMode::Screen => both(BlendFactor::OneMinusDst, BlendFactor::One, BlendOperation::Add),
        BlendMode::Lighten => both(BlendFactor::One, BlendFactor::One, BlendOperation::Max),
        BlendMode::Darken => both(BlendFactor::One, BlendFactor::One, BlendOperation::Min),
        BlendMode::Exclusion => both(BlendFactor::OneMinusDst, BlendFactor::OneMinusSrc, BlendOperation::Add),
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
