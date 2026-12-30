mod build;
mod cache;
mod composite;
mod group_cache;
mod layout;
mod lerp;
mod paint;
mod param_groups;
mod program;
mod scale;
mod transform;

use std::collections::BTreeMap;

pub(crate) use composite::AnchorTransitionParams;
pub(crate) use composite::CompositeBindParams;
pub(crate) use composite::LayerMergeBindParams;
pub(crate) use group_cache::BoundedGroupCache;
pub(crate) use param_groups::ParamGroupCache;
pub use scale::ResampleBindGroupRequest;
use yu_diag::Diag;
use yu_gfx::BlendMode;
use yu_gfx::FilterMode;
pub use yu_shader::plan::CONSTANT_SRC_MODE;
pub use yu_shader::plan::GLYPH_SRC_MODE;
use yu_shader::plan::Program;
pub use yu_shader::plan::QUAD_SRC_MODES;

use crate::wgpu::ScaleFilter;
use crate::wgpu::device::GpuContext;
use crate::wgpu::pipelines::program::ProgramResources;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum RenderKey {
    Quad(BlendMode, bool),
    ConstantBlend,
    Glyph { over: bool, mask: bool },
    Paint { alpha_only: bool },
    Program(Program),
}

impl RenderKey {
    pub(crate) fn program(self) -> Program {
        match self {
            Self::Quad(..) | Self::ConstantBlend | Self::Glyph { mask: false, .. } => Program::Quad,
            Self::Glyph { mask: true, .. } => Program::GlyphMask,
            Self::Paint { .. } => Program::Paint,
            Self::Program(program) => program,
        }
    }

    fn canonical(self) -> Self {
        match self {
            Self::Quad(mode, pixel_alpha) => {
                let (mode, pixel_alpha) = quad_blend_key(mode, pixel_alpha);
                Self::Quad(mode, pixel_alpha)
            }
            Self::ConstantBlend | Self::Glyph { .. } | Self::Paint { .. } | Self::Program(_) => self,
        }
    }

    fn src_mode(self) -> Option<u32> {
        match self {
            Self::Quad(mode, pixel_alpha) => Some(src_mode(mode, pixel_alpha)),
            Self::ConstantBlend => Some(CONSTANT_SRC_MODE),
            Self::Glyph { mask: false, .. } => Some(GLYPH_SRC_MODE),
            Self::Glyph { mask: true, .. } | Self::Paint { .. } | Self::Program(_) => None,
        }
    }

    fn blend(self) -> Option<wgpu::BlendState> {
        match self {
            Self::Quad(mode, pixel_alpha) => Some(blend_state(mode, pixel_alpha)),
            Self::ConstantBlend => Some(constant_blend_state()),
            Self::Glyph { over: true, .. } => Some(glyph_over_blend_state()),
            Self::Glyph { over: false, .. } => Some(wgpu::BlendState::REPLACE),
            Self::Paint { .. } | Self::Program(_) => None,
        }
    }

    fn write_mask(self) -> wgpu::ColorWrites {
        match self {
            Self::Paint { alpha_only: true } => wgpu::ColorWrites::ALPHA,
            Self::Quad(..)
            | Self::ConstantBlend
            | Self::Glyph { .. }
            | Self::Paint { alpha_only: false }
            | Self::Program(_) => wgpu::ColorWrites::ALL,
        }
    }

    pub(crate) fn label(self) -> String {
        let name = match self {
            Self::Quad(mode, pixel_alpha) => {
                return format!("yu-backend-wgpu blend {} pixel_alpha={pixel_alpha}", mode.name());
            }
            Self::ConstantBlend => "blend constant layer alpha".to_owned(),
            Self::Glyph {
                over: true,
                mask: false,
            } => "glyph over".to_owned(),
            Self::Glyph {
                over: false,
                mask: false,
            } => "glyph replace".to_owned(),
            Self::Glyph { over: true, mask: true } => "glyph mask over".to_owned(),
            Self::Glyph {
                over: false,
                mask: true,
            } => "glyph mask replace".to_owned(),
            Self::Paint { alpha_only: true } => "paint alpha".to_owned(),
            Self::Paint { alpha_only: false } => "paint rgba".to_owned(),
            Self::Program(program) => yu_shader::plan::program_spec(program).name.to_owned(),
        };
        format!("yu-backend-wgpu {name}")
    }
}

impl ScaleFilter {
    pub(crate) const fn program(self) -> Program {
        match self {
            Self::Sharp => Program::ScalePsB,
            Self::Bicubic => Program::ScalePsA,
        }
    }
}

pub struct PipelineCache {
    programs: BTreeMap<Program, ProgramResources>,
    samplers: [wgpu::Sampler; 2],
    renders: BTreeMap<RenderKey, wgpu::RenderPipeline>,
    tint_bind_groups: BTreeMap<[u8; 3], wgpu::BindGroup>,
    bind_groups: BoundedGroupCache<(u64, FilterKind)>,
    param_groups: ParamGroupCache,
    scale_groups: BoundedGroupCache<(u64, Program, [u32; 4])>,
    paint_groups: BoundedGroupCache<(bool, [u32; 4])>,
    pub total_pipelines_created: u64,
    pub total_bind_groups_created: u64,
}

impl PipelineCache {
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
            layout: self.group_layout(Program::GlyphMask, 1)?,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        self.tint_bind_groups.insert(tint, bind_group);
        Ok(())
    }
}
