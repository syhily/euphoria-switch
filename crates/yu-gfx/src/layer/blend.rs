mod blend_mode;
mod fixed_pipeline;

pub use blend_mode::BlendMode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendConfidence {
    Confirmed,

    Likely,

    Unverified,

    Unimplemented,

    Unsupported,
}

impl BlendConfidence {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Confirmed => "confirmed",
            Self::Likely => "likely",
            Self::Unverified => "unverified",
            Self::Unimplemented => "unimplemented",
            Self::Unsupported => "unsupported",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageOp {
    Disable,
    SelectArg1,
    SelectArg2,
    Modulate,
    ModulateAlphaAddColor,
}

impl StageOp {
    pub const fn d3d_code(self) -> u8 {
        match self {
            Self::Disable => 1,
            Self::SelectArg1 => 2,
            Self::SelectArg2 => 3,
            Self::Modulate => 4,
            Self::ModulateAlphaAddColor => 16,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageArg {
    Diffuse,
    Current,
    Texture,
    TFactor,
}

impl StageArg {
    pub const fn d3d_code(self) -> u8 {
        match self {
            Self::Diffuse => 0,
            Self::Current => 1,
            Self::Texture => 2,
            Self::TFactor => 3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendFactor {
    Zero,
    One,
    SrcColor,
    InvSrcColor,
    SrcAlpha,
    InvSrcAlpha,
    DestColor,
    InvDestColor,
}

impl BlendFactor {
    pub const fn d3d_code(self) -> u8 {
        match self {
            Self::Zero => 1,
            Self::One => 2,
            Self::SrcColor => 3,
            Self::InvSrcColor => 4,
            Self::SrcAlpha => 5,
            Self::InvSrcAlpha => 6,
            Self::DestColor => 9,
            Self::InvDestColor => 10,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendOp {
    Add,
    Subtract,
    RevSubtract,
    Min,
    Max,
}

impl BlendOp {
    pub const fn d3d_code(self) -> u8 {
        match self {
            Self::Add => 1,
            Self::Subtract => 2,
            Self::RevSubtract => 3,
            Self::Min => 4,
            Self::Max => 5,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StageState {
    pub color_op: StageOp,
    pub color_arg1: Option<StageArg>,
    pub color_arg2: Option<StageArg>,
    pub alpha_op: StageOp,
    pub alpha_arg1: Option<StageArg>,
    pub alpha_arg2: Option<StageArg>,
}

impl StageState {
    pub const fn disabled() -> Self {
        Self {
            color_op: StageOp::Disable,
            color_arg1: None,
            color_arg2: None,
            alpha_op: StageOp::Disable,
            alpha_arg1: None,
            alpha_arg2: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureFactorRule {
    LayerAlphaBlack,

    Unset,

    OpaqueWhite,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FixedPipelineState {
    pub stages: [StageState; 2],
    pub texture_factor: TextureFactorRule,
    pub src_blend: BlendFactor,
    pub dst_blend: BlendFactor,
    pub blend_op: BlendOp,
}
