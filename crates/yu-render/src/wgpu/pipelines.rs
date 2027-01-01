mod bind_groups;
mod blend;
mod build;
mod cache;
mod composite;
mod geometry;
mod group_cache;
mod layout;
mod paint;
mod param_groups;
mod program;
mod scale;
mod transform;

use std::collections::BTreeMap;

pub use blend::blend_state;
pub use blend::constant_blend_state;
pub use blend::glyph_over_blend_state;
pub(crate) use blend::quad_blend_key;
pub use blend::src_mode;
pub(crate) use composite::AnchorTransitionBindParams;
pub(crate) use composite::CompositeBindParams;
pub(crate) use composite::LayerMergeBindParams;
pub(crate) use composite::LerpBindParams;
pub(crate) use geometry::Size4Params;
pub(crate) use group_cache::BoundedGroupCache;
pub use scale::ResampleBindGroupRequest;
use yu_gfx::BlendMode;
use yu_gfx::FilterMode;
pub use yu_shader::plan::CONSTANT_SRC_MODE;
pub use yu_shader::plan::GLYPH_SRC_MODE;
use yu_shader::plan::Program;
pub use yu_shader::plan::QUAD_SRC_MODES;

use crate::wgpu::ScaleFilter;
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

const MAX_PARAM_GROUPS: usize = 1024;

type ParamKey = (Program, [u64; 4], [u32; 12]);

#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) enum GroupRef {
    Bind(u64, FilterKind),

    Param(ParamKey),

    Scale(u64, Program, [u32; 4]),
}

pub struct PipelineCache {
    programs: BTreeMap<Program, ProgramResources>,
    samplers: [wgpu::Sampler; 2],
    renders: BTreeMap<RenderKey, wgpu::RenderPipeline>,
    precompiled_disabled: bool,
    tint_bind_groups: BTreeMap<[u8; 3], wgpu::BindGroup>,
    bind_groups: BoundedGroupCache<(u64, FilterKind)>,
    param_groups: BoundedGroupCache<ParamKey>,
    scale_groups: BoundedGroupCache<(u64, Program, [u32; 4])>,
    pub(super) texture_refs: rustc_hash::FxHashMap<u64, Vec<GroupRef>>,
    paint_groups: BoundedGroupCache<(bool, [u32; 4])>,
    pub total_pipelines_created: u64,
    pub total_bind_groups_created: u64,
}
