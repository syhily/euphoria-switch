mod gfx_state;
pub use gfx_state::GfxState;

pub mod node;
use node::{
    cg_file_trace, decrement_layer_count, gfx_cmd_trace, glyph_trace, LayerTail, MenuEntry,
    MAX_OP_LOG,
};
pub use node::{FrozenVersion, Node};
pub mod config;
pub use config::GfxConfig;
pub mod dispatch;
use dispatch::{alias_legacy_layer_names, arg_type_diag, mark_param_unimplemented};
pub mod text;
pub use text::LayerTexts;
use text::{text_layer_path, GlyphChain, TextPending, TextSurface};
pub mod frame;
use frame::FastCg;
pub use frame::{ProbeCache, TextureSampler};
pub mod cg;
use cg::{
    affine_slot, buffer_sha256_hex, rect_paint_precheck, snapshot_region_display, ImageResult,
    SurfaceEdit,
};
pub use cg::{paint_flag, region_covers_whole, ScaleEdit};
pub mod query;
use query::{
    active_params, clamp_color, clamp_frame, compound_cg_value, find_f64, find_int, find_str,
    find_value, flag, flag_value, int_arg, trunc_f64_to_i64, viewport_to_size,
};
pub mod params;
use params::apply_layer_params;
mod cgact;
mod movie;
mod trace;
mod window;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use rustc_hash::FxHashMap;

use yu_diag::Diag;
use yu_format::text::DisplayConfig;
use yu_format::Codec;
use yu_model::event::{ArgValue, Domain, VmEvent};
use yu_model::tables::BootTables;
use yu_model::value::Value;

use crate::frame::{
    probe_order_from_codes, probe_order_from_codes_v500, Clear, ColorSpace, CompositorFrame,
    TextureFilter, Viewport, WindowState,
};
use crate::layer::{
    BlendConfidence, BlendMode, CopyId, EngineValue, ImageFormat, Layer, LayerId, LayerKind,
    LayerStatus, MovieInfo, MovieOverlay, MovieState, SizeU32, SubtitleOverlay, TextureRef,
    Transition,
};
use crate::op::{
    CopyKind, CopyOp, CopyRegion, CopySource, CopyTiming, ImageAction, ImageOp, ImageTargetBase,
    Op, OpStatus,
};
use crate::pass::{Pass, PassTarget};
use crate::table::ParamTable;
use crate::text::{
    TextDraw, TextDrawKey, TextFlagsSource, TextGlyph, TextGlyphStyle, TextLayoutFrame, TextRun,
    TextStyle, MAX_TEXT_DRAWS_PER_LAYER,
};
use crate::transition::{MaskTransform, TransitionDraw};
use crate::{error, path};

type PixelPaint<'a> = dyn Fn(&mut [u8], u32, u32) + 'a;
pub type TextPaint = Box<PixelPaint<'static>>;
type TextRasterizer = Box<dyn FnMut(&TextDraw) -> Option<TextPaint>>;
type GlyphLoader = Box<dyn Fn(&[u8]) -> Option<std::rc::Rc<crate::surface::Texture>>>;
type AssetLoader = Box<dyn Fn(&[u8]) -> Option<std::rc::Rc<crate::surface::Texture>>>;

pub type TextView<'a> = (&'a [u8], Option<&'a [u8]>, &'a TextStyle, (i64, i64));

fn take_file(
    params: &[(std::rc::Rc<str>, EngineValue, bool)],
    diags: &mut Vec<Diag>,
) -> Option<TextureRef> {
    for (name, value, _offset) in params {
        if &**name != "FILE" {
            continue;
        }
        return match value {
            EngineValue::Str(b) if b.is_empty() => Some(TextureRef::SolidBlack1x1),
            EngineValue::Str(b) => Some(TextureRef::Asset(b.clone())),
            _ => {
                diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `FILE` expects a string",
                ));
                None
            }
        };
    }
    None
}

fn copy_attributes(src: &Layer, dst: &mut Layer) {
    dst.alpha = src.alpha;
    dst.pending_alpha = src.pending_alpha;
    dst.pending_alpha_dirty = src.pending_alpha_dirty;
    dst.blend = src.blend;
    dst.visible = src.visible;

    dst.alpha_aware = src.alpha_aware;
    dst.transform = src.transform.clone();
    dst.parts = src.parts.clone();
    dst.mask = src.mask.clone();
    dst.transition = src.transition.clone();
    dst.clip = src.clip;
    dst.extra = src.extra.clone();
    dst.texture_status = src.texture_status;
    dst.param_status = src.param_status;
    dst.refresh_status();
}
