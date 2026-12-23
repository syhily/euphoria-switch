pub mod cg;
mod cgact;
pub mod config;
mod core;
pub mod dispatch;
pub mod frame;
mod init;
mod layer_size;
mod movie;
pub mod node;
mod op_log;
pub mod params;
pub mod query;
mod snapshot;
pub mod text;
mod window;

pub use core::GfxState;

pub use cg::ScaleEdit;
pub use cg::paint_flag;
pub use cg::region_covers_whole;
pub use cgact::CopyOffsetPair;
pub use config::GfxConfig;
pub use frame::ProbeCache;
pub use frame::TextureSampler;
pub use node::FrozenVersion;
pub use node::Node;
pub use text::LayerTexts;
use yu_diag::Diag;

use crate::error;
use crate::layer::EngineValue;
use crate::layer::Layer;
use crate::layer::TextureRef;
use crate::text::TextDraw;
use crate::text::TextStyle;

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
            EngineValue::Str(b) => Some(TextureRef::Asset(std::sync::Arc::from(b.as_slice()))),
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

fn mode_probe_log() -> &'static std::sync::Mutex<Vec<(String, i64)>> {
    static LOG: std::sync::OnceLock<std::sync::Mutex<Vec<(String, i64)>>> = std::sync::OnceLock::new();
    LOG.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

pub fn record_mode_probe(id: &[u8], mode: i64) {
    if let Ok(mut guard) = mode_probe_log().lock()
        && guard.len() < 500_000
    {
        guard.push((String::from_utf8_lossy(id).into_owned(), mode));
    }
}

pub fn dump_mode_probe(path: &std::path::Path) {
    if let Ok(guard) = mode_probe_log().lock() {
        let mut out = String::new();
        for (id, m) in guard.iter() {
            out.push_str(&format!("{m}\t{id}\n"));
        }
        let _ = std::fs::write(path, out);
    }
}
