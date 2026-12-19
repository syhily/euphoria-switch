mod gfx_state;
pub use gfx_state::GfxState;

pub mod node;
pub use node::FrozenVersion;
use node::LayerTail;
use node::MAX_OP_LOG;
use node::MenuEntry;
pub use node::Node;
use node::decrement_layer_count;
pub mod config;
pub use config::GfxConfig;
pub mod dispatch;
use dispatch::alias_legacy_layer_names;
use dispatch::arg_type_diag;
use dispatch::mark_param_unimplemented;
pub mod text;
use text::GlyphChain;
pub use text::LayerTexts;
use text::TextPending;
use text::TextSurface;
use text::text_layer_path;
pub mod frame;
use frame::FastCg;
pub use frame::ProbeCache;
pub use frame::TextureSampler;
pub mod cg;
use cg::ImageResult;
pub use cg::ScaleEdit;
use cg::SurfaceEdit;
use cg::affine_slot;
use cg::buffer_sha256_hex;
pub use cg::paint_flag;
use cg::rect_paint_precheck;
pub use cg::region_covers_whole;
use cg::snapshot_region_display;
pub mod query;
use query::active_params;
use query::clamp_color;
use query::clamp_frame;
use query::compound_cg_value;
use query::find_f64;
use query::find_int;
use query::find_str;
use query::find_value;
use query::flag;
use query::flag_value;
use query::int_arg;
use query::trunc_f64_to_i64;
use query::viewport_to_size;
pub mod params;
use params::apply_layer_params;
mod cgact;
mod movie;
mod trace;
mod window;

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::sync::Arc;

use rustc_hash::FxHashMap;
use yu_diag::Diag;
use yu_format::Codec;
use yu_format::text::DisplayConfig;
use yu_model::event::ArgValue;
use yu_model::event::Domain;
use yu_model::event::VmEvent;
use yu_model::tables::BootTables;
use yu_model::value::Value;

use crate::error;
use crate::frame::Clear;
use crate::frame::ColorSpace;
use crate::frame::CompositorFrame;
use crate::frame::TextureFilter;
use crate::frame::Viewport;
use crate::frame::WindowState;
use crate::frame::probe_order_from_codes;
use crate::frame::probe_order_from_codes_v500;
use crate::layer::BlendConfidence;
use crate::layer::BlendMode;
use crate::layer::CopyId;
use crate::layer::EngineValue;
use crate::layer::ImageFormat;
use crate::layer::Layer;
use crate::layer::LayerId;
use crate::layer::LayerKind;
use crate::layer::LayerStatus;
use crate::layer::MovieInfo;
use crate::layer::MovieOverlay;
use crate::layer::MovieState;
use crate::layer::SizeU32;
use crate::layer::SubtitleOverlay;
use crate::layer::TextureRef;
use crate::layer::Transition;
use crate::op::CopyKind;
use crate::op::CopyOp;
use crate::op::CopyRegion;
use crate::op::CopySource;
use crate::op::CopyTiming;
use crate::op::ImageAction;
use crate::op::ImageOp;
use crate::op::ImageTargetBase;
use crate::op::Op;
use crate::op::OpStatus;
use crate::pass::Pass;
use crate::pass::PassTarget;
use crate::path;
use crate::table::ParamTable;
use crate::text::MAX_TEXT_DRAWS_PER_LAYER;
use crate::text::TextDraw;
use crate::text::TextDrawKey;
use crate::text::TextFlagsSource;
use crate::text::TextGlyph;
use crate::text::TextGlyphStyle;
use crate::text::TextLayoutFrame;
use crate::text::TextRun;
use crate::text::TextStyle;
use crate::transition::MaskTransform;
use crate::transition::TransitionDraw;

type PixelPaint<'a> = dyn Fn(&mut [u8], u32, u32) + 'a;
pub type TextPaint = Box<PixelPaint<'static>>;
type TextRasterizer = Box<dyn FnMut(&TextDraw) -> Option<TextPaint>>;
type GlyphLoader = Box<dyn Fn(&[u8]) -> Option<std::rc::Rc<crate::surface::Texture>>>;
type AssetLoader = Box<dyn Fn(&[u8]) -> Option<std::rc::Rc<crate::surface::Texture>>>;

pub type TextView<'a> = (&'a [u8], Option<&'a [u8]>, &'a TextStyle, (i64, i64));

fn take_file(params: &[(std::rc::Rc<str>, EngineValue, bool)], diags: &mut Vec<Diag>) -> Option<TextureRef> {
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
