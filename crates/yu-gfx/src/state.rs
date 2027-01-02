mod assets_state;
pub mod catch_up;
mod catch_up_state;
pub mod cg;
mod cgact;
mod chrome;
mod core;
pub(crate) mod deferred;
mod diagnostics;
pub mod dispatch;
pub mod frame;
mod init;
mod layer_tree;
mod movie;
pub mod node;
pub mod params;
mod pointer_state;
pub mod query;
mod resident;
mod script_meta;
mod snapshots;
mod surface_registry;
pub mod text;
mod text_runtime;
mod window;
mod windows_state;

pub use core::GfxConfig;
pub use core::GfxState;

pub use assets_state::Assets;
pub use catch_up::CatchUpStats;
pub use catch_up::FallbackReason;
pub use catch_up_state::CatchUpState;
pub use cg::ScaleEdit;
pub use cg::paint_flag;
pub use cg::region_covers_whole;
pub use cgact::CopyOffsetPair;
pub use chrome::Chrome;
pub use diagnostics::Diagnostics;
pub use frame::ProbeCache;
pub use frame::TextureSampler;
pub use layer_tree::LayerTree;
pub use node::FrozenVersion;
pub use node::Node;
pub use pointer_state::PointerState;
pub use script_meta::ScriptMeta;
pub use surface_registry::PixelLeaf;
pub use surface_registry::PixelTiers;
pub use surface_registry::SurfaceRegistry;
pub use text::LayerTexts;
pub use text_runtime::TextRuntime;
pub use windows_state::WindowsState;
use yu_diag::Diag;

use crate::error;
use crate::layer::EngineValue;
use crate::layer::Layer;
use crate::layer::TextureRef;
use crate::text::TextDraw;
use crate::text::TextStyle;

type PixelPaint<'a> = dyn Fn(&mut [u8], u32, u32) + 'a;
pub type TextPaint = Box<PixelPaint<'static>>;
pub(crate) type TextRasterizer = Box<dyn FnMut(TextPaintRequest<'_>) -> Option<TextPaint>>;
type GlyphLoader = Box<dyn Fn(&[u8]) -> Option<crate::Pixels>>;
pub(crate) type AssetLoader = std::rc::Rc<dyn Fn(&[u8], crate::HoldKind) -> Option<crate::Pixels>>;

pub(crate) const PIXEL_EVICTIONS_PER_TICK: usize = 8;
pub(crate) type MovieLoader = Box<dyn Fn(&[u8], u32) -> Option<crate::Pixels>>;

pub(crate) type AlphaProber = Box<dyn Fn(&[u8]) -> Option<bool>>;
pub type TextView<'a> = (&'a [u8], Option<&'a [u8]>, &'a TextStyle, (i64, i64));
pub enum TextPaintRequest<'a> {
    Draw(&'a TextDraw),
    Layout(&'a crate::text::TextLayoutFrame),
}
pub const CAMOUFLAGE_ASSETS: [(&[u8], &[u8]); 3] = [
    (
        b"\x8b\xd9\x8b}\x89\xf1\x94\xf0\x97p\x83_\x83~\x81[\x89\xe6\x91\x9c/dummy1",
        b"emergency/dummy1",
    ),
    (
        b"\x8b\xd9\x8b}\x89\xf1\x94\xf0\x97p\x83_\x83~\x81[\x89\xe6\x91\x9c/dummy2",
        b"emergency/dummy2",
    ),
    (
        b"\x8b\xd9\x8b}\x89\xf1\x94\xf0\x97p\x83_\x83~\x81[\x89\xe6\x91\x9c/dummy3",
        b"emergency/dummy3",
    ),
];
fn camouflage_asset(b: &[u8]) -> &[u8] {
    CAMOUFLAGE_ASSETS
        .iter()
        .find(|(from, _)| *from == b)
        .map_or(b, |(_, to)| *to)
}
fn take_file(params: &[(std::rc::Rc<str>, EngineValue, bool)], diags: &mut Vec<Diag>) -> Option<TextureRef> {
    for (name, value, _offset) in params {
        if &**name != "FILE" {
            continue;
        }
        return match value {
            EngineValue::Str(b) if b.is_empty() => Some(TextureRef::SolidBlack1x1),
            EngineValue::Str(b) => Some(TextureRef::Asset(std::sync::Arc::from(camouflage_asset(b)))),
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
    dst.mask.clone_from(&src.mask);
    dst.transition.clone_from(&src.transition);
    dst.clip = src.clip;
    dst.extra = src.extra.clone();
    dst.texture_status = src.texture_status;
    dst.param_status = src.param_status;
    dst.refresh_status();
}
