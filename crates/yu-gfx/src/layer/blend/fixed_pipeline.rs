use crate::layer::blend::BlendMode;
use crate::layer::blend::FixedPipelineState;
use crate::layer::blend::StageState;
use crate::layer::blend::TextureFactorRule;

impl BlendMode {
    pub fn fixed_state(self) -> Option<FixedPipelineState> {
        use crate::layer::blend::BlendFactor as B;
        use crate::layer::blend::BlendOp as O;
        use crate::layer::blend::StageArg as A;
        use crate::layer::blend::StageOp as P;

        let disable = StageState::disabled();
        Some(match self.engine_effective() {
            Self::Normal => FixedPipelineState {
                stages: [
                    StageState {
                        color_op: P::SelectArg1,
                        color_arg1: Some(A::Texture),
                        color_arg2: None,
                        alpha_op: P::Modulate,
                        alpha_arg1: Some(A::Texture),
                        alpha_arg2: Some(A::TFactor),
                    },
                    disable,
                ],
                texture_factor: TextureFactorRule::LayerAlphaBlack,
                src_blend: B::SrcAlpha,
                dst_blend: B::InvSrcAlpha,
                blend_op: O::Add,
            },
            Self::Add => FixedPipelineState {
                stages: [
                    StageState {
                        color_op: P::SelectArg1,
                        color_arg1: Some(A::Texture),
                        color_arg2: None,
                        alpha_op: P::Modulate,
                        alpha_arg1: Some(A::Texture),
                        alpha_arg2: Some(A::Diffuse),
                    },
                    disable,
                ],
                texture_factor: TextureFactorRule::Unset,
                src_blend: B::SrcAlpha,
                dst_blend: B::One,
                blend_op: O::Add,
            },
            Self::Subtract => FixedPipelineState {
                stages: [
                    StageState {
                        color_op: P::Modulate,
                        color_arg1: Some(A::Texture),
                        color_arg2: Some(A::Diffuse),
                        alpha_op: P::Modulate,
                        alpha_arg1: Some(A::Texture),
                        alpha_arg2: Some(A::Diffuse),
                    },
                    disable,
                ],
                texture_factor: TextureFactorRule::Unset,
                src_blend: B::Zero,
                dst_blend: B::InvSrcColor,
                blend_op: O::RevSubtract,
            },
            Self::Multiply => FixedPipelineState {
                stages: [
                    StageState {
                        color_op: P::Modulate,
                        color_arg1: Some(A::Texture),
                        color_arg2: Some(A::Diffuse),
                        alpha_op: P::SelectArg1,
                        alpha_arg1: Some(A::Texture),
                        alpha_arg2: Some(A::Diffuse),
                    },
                    StageState {
                        color_op: P::ModulateAlphaAddColor,
                        color_arg1: Some(A::Current),
                        color_arg2: Some(A::Texture),
                        alpha_op: P::SelectArg1,
                        alpha_arg1: Some(A::Current),
                        alpha_arg2: None,
                    },
                ],
                texture_factor: TextureFactorRule::OpaqueWhite,
                src_blend: B::Zero,
                dst_blend: B::SrcColor,
                blend_op: O::Add,
            },
            Self::Screen => FixedPipelineState {
                stages: [
                    StageState {
                        color_op: P::Modulate,
                        color_arg1: Some(A::Texture),
                        color_arg2: Some(A::Diffuse),
                        alpha_op: P::Modulate,
                        alpha_arg1: Some(A::Texture),
                        alpha_arg2: Some(A::Diffuse),
                    },
                    StageState {
                        color_op: P::ModulateAlphaAddColor,
                        color_arg1: Some(A::Current),
                        color_arg2: Some(A::Texture),
                        alpha_op: P::SelectArg1,
                        alpha_arg1: Some(A::Current),
                        alpha_arg2: None,
                    },
                ],
                texture_factor: TextureFactorRule::Unset,
                src_blend: B::InvDestColor,
                dst_blend: B::One,
                blend_op: O::Add,
            },
            Self::Lighten => FixedPipelineState {
                stages: [
                    StageState {
                        color_op: P::Modulate,
                        color_arg1: Some(A::Texture),
                        color_arg2: Some(A::Diffuse),
                        alpha_op: P::Modulate,
                        alpha_arg1: Some(A::Texture),
                        alpha_arg2: Some(A::Diffuse),
                    },
                    disable,
                ],
                texture_factor: TextureFactorRule::Unset,
                src_blend: B::One,
                dst_blend: B::One,
                blend_op: O::Max,
            },
            Self::Darken => FixedPipelineState {
                stages: [
                    StageState {
                        color_op: P::Modulate,
                        color_arg1: Some(A::Texture),
                        color_arg2: Some(A::Diffuse),
                        alpha_op: P::Modulate,
                        alpha_arg1: Some(A::Texture),
                        alpha_arg2: Some(A::Diffuse),
                    },
                    StageState {
                        color_op: P::ModulateAlphaAddColor,
                        color_arg1: Some(A::Current),
                        color_arg2: Some(A::TFactor),
                        alpha_op: P::SelectArg1,
                        alpha_arg1: Some(A::Current),
                        alpha_arg2: None,
                    },
                ],
                texture_factor: TextureFactorRule::OpaqueWhite,
                src_blend: B::One,
                dst_blend: B::One,
                blend_op: O::Min,
            },
            Self::Exclusion => FixedPipelineState {
                stages: [
                    StageState {
                        color_op: P::Modulate,
                        color_arg1: Some(A::Texture),
                        color_arg2: Some(A::Diffuse),
                        alpha_op: P::Modulate,
                        alpha_arg1: Some(A::Texture),
                        alpha_arg2: Some(A::Diffuse),
                    },
                    disable,
                ],
                texture_factor: TextureFactorRule::Unset,
                src_blend: B::InvDestColor,
                dst_blend: B::InvSrcColor,
                blend_op: O::Add,
            },
            _ => return None,
        })
    }
}
