mod blend;
mod build;
mod cache;
mod composite;
mod group_cache;
mod layout;
mod paint;
mod param_groups;
mod scale;
mod transform;

use std::collections::BTreeMap;

pub(crate) use composite::AnchorTransitionParams;
pub(crate) use composite::CompositeBindParams;
pub(crate) use composite::LayerMergeBindParams;
pub(crate) use group_cache::BoundedGroupCache;
pub(crate) use param_groups::ParamGroupCache;
pub(crate) use param_groups::ParamKind;
pub(crate) use param_groups::create_group;
pub(crate) use param_groups::create_uniform_buffer;
pub use scale::ResampleBindGroupRequest;
use yu_diag::Diag;
use yu_gfx::BlendMode;
use yu_gfx::FilterMode;
pub use yu_shader::plan::CONSTANT_SRC_MODE;
pub use yu_shader::plan::GLYPH_SRC_MODE;
pub use yu_shader::plan::QUAD_SRC_MODES;

use crate::wgpu::ScaleFilter;
use crate::wgpu::device::GpuContext;

pub const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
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
pub(crate) fn quad_blend_key(mode: BlendMode, pixel_alpha: bool) -> (BlendMode, bool) {
    match mode {
        BlendMode::Normal
        | BlendMode::Add
        | BlendMode::Subtract
        | BlendMode::Multiply
        | BlendMode::Screen
        | BlendMode::Lighten
        | BlendMode::Darken
        | BlendMode::Exclusion => (mode, pixel_alpha),
        _ => (BlendMode::Normal, false),
    }
}
pub fn blend_state(mode: BlendMode, pixel_alpha: bool) -> wgpu::BlendState {
    pub(crate) use wgpu::BlendComponent;
    pub(crate) use wgpu::BlendFactor;
    pub(crate) use wgpu::BlendOperation;

    let color = |src_factor, dst_factor, operation| BlendComponent {
        src_factor,
        dst_factor,
        operation,
    };

    let both = |src_factor, dst_factor, operation| wgpu::BlendState {
        color: color(src_factor, dst_factor, operation),
        alpha: color(src_factor, dst_factor, operation),
    };
    let keep_dst_alpha = wgpu::BlendState {
        alpha: color(BlendFactor::Zero, BlendFactor::One, BlendOperation::Add),
        ..both(BlendFactor::Zero, BlendFactor::One, BlendOperation::Add)
    };
    let (mode, _) = quad_blend_key(mode, pixel_alpha);
    match mode {
        BlendMode::Add => wgpu::BlendState {
            color: color(BlendFactor::SrcAlpha, BlendFactor::One, BlendOperation::Add),
            alpha: color(BlendFactor::Zero, BlendFactor::One, BlendOperation::Add),
        },
        BlendMode::Subtract => wgpu::BlendState {
            color: color(
                BlendFactor::OneMinusDst,
                BlendFactor::OneMinusSrcAlpha,
                BlendOperation::Add,
            ),
            ..keep_dst_alpha
        },
        BlendMode::Multiply => wgpu::BlendState {
            color: color(BlendFactor::Dst, BlendFactor::Zero, BlendOperation::Add),
            ..keep_dst_alpha
        },
        BlendMode::Screen => both(BlendFactor::OneMinusDst, BlendFactor::One, BlendOperation::Add),
        BlendMode::Lighten => wgpu::BlendState {
            color: color(BlendFactor::One, BlendFactor::One, BlendOperation::Max),
            ..keep_dst_alpha
        },
        BlendMode::Darken => wgpu::BlendState {
            color: color(BlendFactor::One, BlendFactor::One, BlendOperation::Min),
            ..keep_dst_alpha
        },
        BlendMode::Exclusion => wgpu::BlendState {
            color: color(BlendFactor::OneMinusDst, BlendFactor::OneMinusSrc, BlendOperation::Add),
            ..keep_dst_alpha
        },
        _ => both(
            BlendFactor::SrcAlpha,
            BlendFactor::OneMinusSrcAlpha,
            BlendOperation::Add,
        ),
    }
}
pub fn src_mode(mode: BlendMode, pixel_alpha: bool) -> u32 {
    let (mode, pixel_alpha) = quad_blend_key(mode, pixel_alpha);
    match (mode, pixel_alpha) {
        (BlendMode::Normal | BlendMode::Add, false) => 0,
        (BlendMode::Normal, true) | (BlendMode::Add, true) => 1,
        (BlendMode::Subtract, false) => 3,
        (BlendMode::Subtract, true) => 4,
        (BlendMode::Multiply, false) => 5,
        (BlendMode::Screen, false) => 6,
        (BlendMode::Screen, true) => 7,
        (BlendMode::Lighten, false) => 8,
        (BlendMode::Lighten, true) => 9,
        (BlendMode::Darken, false) => 10,
        (BlendMode::Darken, true) => 11,
        (BlendMode::Multiply, true) => 12,
        (BlendMode::Exclusion, false) => 6,
        (BlendMode::Exclusion, true) => 7,
        _ => 0,
    }
}
pub fn glyph_over_blend_state() -> wgpu::BlendState {
    pub(crate) use wgpu::BlendComponent;
    pub(crate) use wgpu::BlendFactor;
    pub(crate) use wgpu::BlendOperation;

    let color = |src_factor, dst_factor, operation| BlendComponent {
        src_factor,
        dst_factor,
        operation,
    };
    wgpu::BlendState {
        color: color(
            BlendFactor::SrcAlpha,
            BlendFactor::OneMinusSrcAlpha,
            BlendOperation::Add,
        ),
        alpha: color(BlendFactor::One, BlendFactor::OneMinusSrcAlpha, BlendOperation::Add),
    }
}
pub fn constant_blend_state() -> wgpu::BlendState {
    pub(crate) use wgpu::BlendComponent;
    pub(crate) use wgpu::BlendFactor;
    pub(crate) use wgpu::BlendOperation;

    let color = |src_factor, dst_factor, operation| BlendComponent {
        src_factor,
        dst_factor,
        operation,
    };
    wgpu::BlendState {
        color: color(
            BlendFactor::Constant,
            BlendFactor::OneMinusConstant,
            BlendOperation::Add,
        ),
        alpha: color(BlendFactor::One, BlendFactor::OneMinusConstant, BlendOperation::Add),
    }
}
const PAINT_SHADER: &str = crate::wgpu::shaders::PAINT;
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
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
    quad_shader: wgpu::ShaderModule,
    bind_group_layout: wgpu::BindGroupLayout,
    layout: wgpu::PipelineLayout,
    samplers: [wgpu::Sampler; 2],
    pipelines: BTreeMap<(BlendMode, bool, bool), wgpu::RenderPipeline>,
    constant_pipeline: Option<wgpu::RenderPipeline>,
    glyph_over_pipeline: Option<wgpu::RenderPipeline>,
    glyph_replace_pipeline: Option<wgpu::RenderPipeline>,
    glyph_mask_shader: wgpu::ShaderModule,
    glyph_mask_pipeline_layout: wgpu::PipelineLayout,
    glyph_mask_tint_layout: wgpu::BindGroupLayout,
    glyph_mask_over_pipeline: Option<wgpu::RenderPipeline>,
    glyph_mask_replace_pipeline: Option<wgpu::RenderPipeline>,
    tint_bind_groups: BTreeMap<[u8; 3], wgpu::BindGroup>,
    bind_groups: BoundedGroupCache<(u64, FilterKind)>,
    param_groups: ParamGroupCache,
    scale_layout: wgpu::BindGroupLayout,
    scale_pipeline_layout: wgpu::PipelineLayout,
    scale_shaders: [wgpu::ShaderModule; 2],
    scale_pipelines: [Option<wgpu::RenderPipeline>; 2],
    scale_groups: BoundedGroupCache<(u64, ScaleVariant, [u32; 4])>,
    paint_layout: wgpu::BindGroupLayout,
    paint_pipeline_layout: wgpu::PipelineLayout,
    paint_shader: wgpu::ShaderModule,
    paint_pipelines: [Option<wgpu::RenderPipeline>; 2],
    lerp_shader: wgpu::ShaderModule,
    lerp_layout: wgpu::BindGroupLayout,
    lerp_pipeline_layout: wgpu::PipelineLayout,
    lerp_pipeline: Option<wgpu::RenderPipeline>,
    layer_merge_shader: wgpu::ShaderModule,
    layer_merge_layout: wgpu::BindGroupLayout,
    layer_merge_pipeline_layout: wgpu::PipelineLayout,
    layer_merge_pipeline: Option<wgpu::RenderPipeline>,
    paint_groups: BoundedGroupCache<(bool, [u32; 4])>,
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
impl PipelineCache {
    pub(crate) fn constant_pipeline(&self) -> Option<&wgpu::RenderPipeline> {
        self.constant_pipeline.as_ref()
    }

    pub(crate) fn glyph_over_pipeline(&self) -> Option<&wgpu::RenderPipeline> {
        self.glyph_over_pipeline.as_ref()
    }

    pub(crate) fn glyph_replace_pipeline(&self) -> Option<&wgpu::RenderPipeline> {
        self.glyph_replace_pipeline.as_ref()
    }

    pub(crate) fn glyph_mask_over_pipeline(&self) -> Option<&wgpu::RenderPipeline> {
        self.glyph_mask_over_pipeline.as_ref()
    }

    pub(crate) fn glyph_mask_replace_pipeline(&self) -> Option<&wgpu::RenderPipeline> {
        self.glyph_mask_replace_pipeline.as_ref()
    }

    pub(crate) fn tint_bind_group(&self, tint: [u8; 3]) -> Option<&wgpu::BindGroup> {
        self.tint_bind_groups.get(&tint)
    }

    pub(crate) fn ensure_tint_bind_group(&mut self, ctx: &GpuContext, tint: [u8; 3]) -> Result<(), Diag> {
        if self.tint_bind_groups.contains_key(&tint) {
            return Ok(());
        }
        let [r, g, b] = tint;
        let data = [f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0, 1.0];
        let buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("yu-backend-wgpu glyph tint"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        ctx.queue.write_buffer(&buffer, 0, bytemuck::cast_slice(&data));
        let bind_group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("yu-backend-wgpu glyph tint"),
            layout: &self.glyph_mask_tint_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        self.tint_bind_groups.insert(tint, bind_group);
        Ok(())
    }
}
