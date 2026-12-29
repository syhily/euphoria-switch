use wgpu_hal as hal;
use wgpu_types as wgt;

use crate::deko3d::DkBlendFactor;
use crate::deko3d::DkBlendOp;
use crate::deko3d::DkCompareOp;
use crate::deko3d::DkStencilOp;
use crate::deko3d::DkVtxAttribSize;
use crate::deko3d::DkVtxAttribType;
use crate::deko3d::pipeline::ComputePipeline;

pub(crate) fn compare_op(c: wgt::CompareFunction) -> DkCompareOp {
    use DkCompareOp as D;
    use wgt::CompareFunction as C;

    match c {
        C::Never => D::DkCompareOp_Never,
        C::Less => D::DkCompareOp_Less,
        C::Equal => D::DkCompareOp_Equal,
        C::LessEqual => D::DkCompareOp_Lequal,
        C::Greater => D::DkCompareOp_Greater,
        C::NotEqual => D::DkCompareOp_NotEqual,
        C::GreaterEqual => D::DkCompareOp_Gequal,
        C::Always => D::DkCompareOp_Always,
    }
}

pub(crate) fn stencil_op(o: wgt::StencilOperation) -> DkStencilOp {
    use DkStencilOp as D;
    use wgt::StencilOperation as S;

    match o {
        S::Keep => D::DkStencilOp_Keep,
        S::Zero => D::DkStencilOp_Zero,
        S::Replace => D::DkStencilOp_Replace,
        S::Invert => D::DkStencilOp_Invert,
        S::IncrementClamp => D::DkStencilOp_Incr,
        S::DecrementClamp => D::DkStencilOp_Decr,
        S::IncrementWrap => D::DkStencilOp_IncrWrap,
        S::DecrementWrap => D::DkStencilOp_DecrWrap,
    }
}

pub(crate) fn blend_op(o: wgt::BlendOperation) -> DkBlendOp {
    use DkBlendOp as D;
    use wgt::BlendOperation as B;

    match o {
        B::Add => D::DkBlendOp_Add,
        B::Subtract => D::DkBlendOp_Sub,
        B::ReverseSubtract => D::DkBlendOp_RevSub,
        B::Min => D::DkBlendOp_Min,
        B::Max => D::DkBlendOp_Max,
    }
}

pub(crate) fn blend_factor(f: wgt::BlendFactor) -> DkBlendFactor {
    use DkBlendFactor as D;
    use wgt::BlendFactor as B;

    match f {
        B::Zero => D::DkBlendFactor_Zero,
        B::One => D::DkBlendFactor_One,
        B::Src => D::DkBlendFactor_SrcColor,
        B::OneMinusSrc => D::DkBlendFactor_InvSrcColor,
        B::SrcAlpha => D::DkBlendFactor_SrcAlpha,
        B::OneMinusSrcAlpha => D::DkBlendFactor_InvSrcAlpha,
        B::Dst => D::DkBlendFactor_DstColor,
        B::OneMinusDst => D::DkBlendFactor_InvDstColor,
        B::DstAlpha => D::DkBlendFactor_DstAlpha,
        B::OneMinusDstAlpha => D::DkBlendFactor_InvDstAlpha,
        B::SrcAlphaSaturated => D::DkBlendFactor_SrcAlphaSaturate,
        B::Constant => D::DkBlendFactor_ConstColor,
        B::OneMinusConstant => D::DkBlendFactor_InvConstColor,
        B::Src1 => D::DkBlendFactor_Src1Color,
        B::OneMinusSrc1 => D::DkBlendFactor_InvSrc1Color,
        B::Src1Alpha => D::DkBlendFactor_Src1Alpha,
        B::OneMinusSrc1Alpha => D::DkBlendFactor_InvSrc1Alpha,
    }
}

pub(crate) fn vertex_format(f: wgt::VertexFormat) -> (DkVtxAttribSize, DkVtxAttribType, bool) {
    use DkVtxAttribSize as S;
    use DkVtxAttribType as T;
    use wgt::VertexFormat as V;

    let (s, t) = match f {
        V::Uint8 => (S::DkVtxAttribSize_1x8, T::DkVtxAttribType_Uint),
        V::Uint8x2 => (S::DkVtxAttribSize_2x8, T::DkVtxAttribType_Uint),
        V::Uint8x4 => (S::DkVtxAttribSize_4x8, T::DkVtxAttribType_Uint),
        V::Sint8 => (S::DkVtxAttribSize_1x8, T::DkVtxAttribType_Sint),
        V::Sint8x2 => (S::DkVtxAttribSize_2x8, T::DkVtxAttribType_Sint),
        V::Sint8x4 => (S::DkVtxAttribSize_4x8, T::DkVtxAttribType_Sint),
        V::Unorm8 => (S::DkVtxAttribSize_1x8, T::DkVtxAttribType_Unorm),
        V::Unorm8x2 => (S::DkVtxAttribSize_2x8, T::DkVtxAttribType_Unorm),
        V::Unorm8x4 => (S::DkVtxAttribSize_4x8, T::DkVtxAttribType_Unorm),
        V::Snorm8 => (S::DkVtxAttribSize_1x8, T::DkVtxAttribType_Snorm),
        V::Snorm8x2 => (S::DkVtxAttribSize_2x8, T::DkVtxAttribType_Snorm),
        V::Snorm8x4 => (S::DkVtxAttribSize_4x8, T::DkVtxAttribType_Snorm),
        V::Uint16 => (S::DkVtxAttribSize_1x16, T::DkVtxAttribType_Uint),
        V::Uint16x2 => (S::DkVtxAttribSize_2x16, T::DkVtxAttribType_Uint),
        V::Uint16x4 => (S::DkVtxAttribSize_4x16, T::DkVtxAttribType_Uint),
        V::Sint16 => (S::DkVtxAttribSize_1x16, T::DkVtxAttribType_Sint),
        V::Sint16x2 => (S::DkVtxAttribSize_2x16, T::DkVtxAttribType_Sint),
        V::Sint16x4 => (S::DkVtxAttribSize_4x16, T::DkVtxAttribType_Sint),
        V::Unorm16 => (S::DkVtxAttribSize_1x16, T::DkVtxAttribType_Unorm),
        V::Unorm16x2 => (S::DkVtxAttribSize_2x16, T::DkVtxAttribType_Unorm),
        V::Unorm16x4 => (S::DkVtxAttribSize_4x16, T::DkVtxAttribType_Unorm),
        V::Snorm16 => (S::DkVtxAttribSize_1x16, T::DkVtxAttribType_Snorm),
        V::Snorm16x2 => (S::DkVtxAttribSize_2x16, T::DkVtxAttribType_Snorm),
        V::Snorm16x4 => (S::DkVtxAttribSize_4x16, T::DkVtxAttribType_Snorm),
        V::Float16 => (S::DkVtxAttribSize_1x16, T::DkVtxAttribType_Float),
        V::Float16x2 => (S::DkVtxAttribSize_2x16, T::DkVtxAttribType_Float),
        V::Float16x4 => (S::DkVtxAttribSize_4x16, T::DkVtxAttribType_Float),
        V::Float32 => (S::DkVtxAttribSize_1x32, T::DkVtxAttribType_Float),
        V::Float32x2 => (S::DkVtxAttribSize_2x32, T::DkVtxAttribType_Float),
        V::Float32x3 => (S::DkVtxAttribSize_3x32, T::DkVtxAttribType_Float),
        V::Float32x4 => (S::DkVtxAttribSize_4x32, T::DkVtxAttribType_Float),
        V::Uint32 => (S::DkVtxAttribSize_1x32, T::DkVtxAttribType_Uint),
        V::Uint32x2 => (S::DkVtxAttribSize_2x32, T::DkVtxAttribType_Uint),
        V::Uint32x3 => (S::DkVtxAttribSize_3x32, T::DkVtxAttribType_Uint),
        V::Uint32x4 => (S::DkVtxAttribSize_4x32, T::DkVtxAttribType_Uint),
        V::Sint32 => (S::DkVtxAttribSize_1x32, T::DkVtxAttribType_Sint),
        V::Sint32x2 => (S::DkVtxAttribSize_2x32, T::DkVtxAttribType_Sint),
        V::Sint32x3 => (S::DkVtxAttribSize_3x32, T::DkVtxAttribType_Sint),
        V::Sint32x4 => (S::DkVtxAttribSize_4x32, T::DkVtxAttribType_Sint),
        V::Unorm10_10_10_2 => (S::DkVtxAttribSize_10_10_10_2, T::DkVtxAttribType_Unorm),
        V::Unorm8x4Bgra => return (S::DkVtxAttribSize_4x8, T::DkVtxAttribType_Unorm, true),

        _ => (S::DkVtxAttribSize_1x32, T::DkVtxAttribType_Float),
    };
    (s, t, false)
}

impl hal::ComputePipeline for ComputePipeline {
    fn get_subgroup_size(&self) -> Option<u32> {
        None
    }
}
