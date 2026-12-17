#![allow(clippy::result_large_err)]
#![forbid(unsafe_code)]

pub mod error;
pub mod frame;
pub mod group;
pub mod host;
pub mod json;
pub mod layer;
pub mod op;
pub mod pass;
pub mod path;
pub mod state;
pub mod surface;
pub use surface::scale::ScaleProfile;
pub use surface::{FrozenAsset, FrozenSurface, ResidentAssets};
pub mod table;
pub mod text;
pub mod transition;

pub use error::{DiagAt, FrameDiag, MAX_FRAME_AT};
pub use frame::{
    probe_order_from_codes, probe_order_from_codes_v500, Clear, ColorSpace, CompositorFrame,
    FilterMode, FilterSource, FrozenFill, MipFilter, ScreenSnapshot, TextureFilter, Viewport,
    WindowState,
};
pub use group::GroupDraw;
pub use host::{GfxHost, LayerCapture};
pub use layer::{
    fixed_pipeline_alpha, mask_transition_alpha, mask_transition_normal, shader_alpha, Affine,
    BlendConfidence, BlendFactor, BlendMode, BlendOp, CopyId, EngineValue, FixedPipelineState,
    ImageFormat, Layer, LayerId, LayerKind, LayerStatus, MovieInfo, MovieOverlay, MovieState,
    RectI, SizeU32, StageArg, StageOp, StageState, SubtitleOverlay, TextureFactorRule, TextureRef,
    Transform, Transition,
};
pub use op::{
    CopyKind, CopyOp, CopyRegion, CopySource, CopyTiming, ImageAction, ImageOp, ImageTargetBase,
    MaskDraw, Op, OpStatus,
};
pub use pass::{Pass, PassTarget};
pub use state::{GfxConfig, GfxState, TextView, TextureSampler};
pub use table::{ParamTable, ResolvedArg};
pub use text::{
    GlyphAtlasRef, TextDraw, TextDrawKey, TextFlagsSource, TextFontRequest, TextGlyph,
    TextGlyphStyle, TextImage, TextLayoutFrame, TextRun, TextStroke, TextStyle,
};
pub use transition::{MaskTransform, TransitionDraw};

#[cfg(test)]
pub(crate) mod test_evidence;
