mod texture_store;
pub use texture_store::TextureStore;
mod decode;
pub use decode::{decode_asset, decode_bmp32_bgra};

mod budget;
mod frame;
mod load;
mod movie;
mod prefetch;

use rustc_hash::{FxHashMap, FxHashSet};

use yu_gfx::{ImageFormat, TextureRef};
use yu_log::{Boundary, Diag, Severity};
use yu_vfs::{Codec, DataSource, EntryKind, LookupKey};

#[cfg(any(target_os = "android", target_os = "horizon"))]
use crate::core::tuning::PngBackend;
use crate::core::tuning::RenderTuning;

pub mod code {

    pub const MISSING: &str = "asset.missing";

    pub const DECODE: &str = "asset.decode";

    pub const UNSUPPORTED: &str = "asset.unsupported";

    pub const MOVIE: &str = "asset.movie";
}

pub use yu_gfx::surface::Texture;

pub const SOLID_BLACK_PX: [u8; 4] = [0, 0, 0, 255];

pub const SOLID_EMPTY: [u8; 4] = [0, 0, 0, 0];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetIssue {
    pub key: Vec<u8>,

    pub code: String,

    pub detail: String,
}

impl AssetIssue {
    pub fn key_display(&self) -> String {
        display_bytes(&self.key)
    }
}

const MAX_FAILED_CACHE_ENTRIES: usize = 4096;

type CacheKey = std::rc::Rc<[u8]>;

pub(crate) struct Cached {
    resolved: Option<CacheKey>,

    result: Result<std::rc::Rc<Texture>, Diag>,
}

struct Entry {
    cached: Cached,
    bytes: usize,
    used: u64,
    inserted: u64,

    issue: Option<std::rc::Rc<AssetIssue>>,
}

struct PrefetchJob {
    key: Vec<u8>,
    resolved: Vec<u8>,
    lookup: LookupKey,
}

enum PrefetchOutcome {
    Decoded(Result<Texture, String>, bool),
    ReadFailed,
}

struct PrefetchDone {
    key: Vec<u8>,
    resolved: Vec<u8>,
    outcome: PrefetchOutcome,
}

struct Prefetched {
    tex: std::rc::Rc<Texture>,
    resolved: Vec<u8>,
    used: u64,
    alpha_channel: bool,
}

pub struct PrefetchWorker {
    jobs: Option<std::sync::mpsc::Sender<PrefetchJob>>,
    done: std::sync::mpsc::Receiver<PrefetchDone>,
    handle: Option<std::thread::JoinHandle<()>>,

    pub pending: FxHashSet<Vec<u8>>,
}

impl Drop for PrefetchWorker {
    fn drop(&mut self) {
        self.jobs.take();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

const PREFETCH_MAX_PENDING: usize = 32;

#[derive(Clone)]
pub enum MovieSlot {
    Missing,

    Ready {
        path: Vec<u8>,
        container: std::rc::Rc<yu_format::ymv::DecryptedYmv>,
    },

    Indexed {
        path: Vec<u8>,
        lookup: LookupKey,
        index: std::rc::Rc<yu_format::ymv::YmvIndex>,
    },

    Broken {
        path: Vec<u8>,
        code: String,
        detail: String,
    },
}

fn live_asset_keys(frame: &yu_gfx::CompositorFrame) -> FxHashSet<&[u8]> {
    use yu_gfx::Op;

    fn add_texture<'a>(out: &mut FxHashSet<&'a [u8]>, texture: &'a TextureRef) {
        if let TextureRef::Asset(key) = texture {
            out.insert(key.as_slice());
        }
    }

    let mut out = FxHashSet::default();
    for layer in &frame.layers {
        add_texture(&mut out, &layer.texture);
    }
    for draw in frame.text_draws.iter() {
        if let Some(image) = &draw.image {
            out.insert(image.asset.as_slice());
        }
    }
    for pass in &frame.passes {
        for op in &pass.ops {
            match op {
                Op::Layer(layer) => add_texture(&mut out, &layer.texture),
                Op::Group(group) => add_texture(&mut out, &group.layer.texture),
                Op::Transition(transition) => {
                    add_texture(&mut out, &transition.from);
                    if let Some(to) = &transition.to {
                        add_texture(&mut out, to);
                    }
                }
                Op::Mask(mask) => add_texture(&mut out, &mask.layer.texture),
                Op::Copy(copy) => {
                    if let Some(texture) = &copy.source_texture {
                        add_texture(&mut out, texture);
                    }
                }
                Op::Image(image) => {
                    if let Some(texture) = &image.source_texture {
                        add_texture(&mut out, texture);
                    }
                }
            }
        }
    }
    out
}

fn movie_frame_error(path: &[u8], asset: &[u8], frame: u32, frames: u32) -> Cached {
    Cached {
        resolved: Some(std::rc::Rc::from(path)),
        result: Err(Diag::recoverable(code::MOVIE, Boundary::Data)
            .at_data(asset.to_vec(), 0)
            .with_detail(format!(
                "frame number {frame} out of range ({frames} frames; the gfx side should have clamped)"
            ))),
    }
}

fn unimplemented(code: &'static str, path: Vec<u8>, detail: impl Into<String>) -> Diag {
    Diag::new(code, Severity::Unimplemented, Boundary::Data)
        .at_data(path, 0)
        .with_detail(detail)
}

pub fn has_extension(key: &[u8], codec: Codec) -> bool {
    let name = last_component(key, codec);
    match name.iter().rposition(|&b| b == b'.') {
        Some(0) | None => false,
        Some(_) => true,
    }
}

pub fn last_component(key: &[u8], codec: Codec) -> &[u8] {
    let mut start = 0;
    let mut i = 0;
    while i < key.len() {
        let step = if key[i] >= 0x80 && codec.is_lead(key[i]) && i + 1 < key.len() {
            2
        } else {
            1
        };
        if step == 1 && (key[i] == b'/' || key[i] == b'\\') {
            start = i + 1;
        }
        i += step;
    }
    &key[start..]
}

fn split_dir_name(key: &[u8], codec: Codec) -> (&[u8], &[u8]) {
    let name = last_component(key, codec);
    let dir_len = key.len() - name.len();
    (&key[..dir_len], name)
}

fn strip_image_ext(text: &str) -> &str {
    const EXTS: [&str; 10] = [
        ".png", ".bmp", ".jpg", ".jpeg", ".gif", ".psb", ".ydg", ".jxl", ".qoi", ".avif",
    ];
    let bytes = text.as_bytes();
    for ext in EXTS {
        if bytes.len() > ext.len()
            && bytes[bytes.len() - ext.len()..].eq_ignore_ascii_case(ext.as_bytes())
        {
            return &text[..bytes.len() - ext.len()];
        }
    }
    text
}

fn ends_with_ascii_ci(name: &[u8], suffix: &[u8]) -> bool {
    name.len() >= suffix.len() && name[name.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
}

pub fn known_extension_format(key: &[u8]) -> Option<ImageFormat> {
    if ends_with_ascii_ci(key, b".png") {
        Some(ImageFormat::Png)
    } else if ends_with_ascii_ci(key, b".bmp") {
        Some(ImageFormat::Bmp)
    } else if ends_with_ascii_ci(key, b".jpg") || ends_with_ascii_ci(key, b".jpeg") {
        Some(ImageFormat::Jpg)
    } else if ends_with_ascii_ci(key, b".gif") {
        Some(ImageFormat::Gif)
    } else if ends_with_ascii_ci(key, b".psb") {
        Some(ImageFormat::Psb)
    } else if ends_with_ascii_ci(key, b".ydg") {
        Some(ImageFormat::Ydg)
    } else if ends_with_ascii_ci(key, b".jxl") {
        Some(ImageFormat::Jxl)
    } else if ends_with_ascii_ci(key, b".qoi") {
        Some(ImageFormat::Qoi)
    } else if ends_with_ascii_ci(key, b".avif") {
        Some(ImageFormat::Avif)
    } else if ends_with_ascii_ci(key, b".webp") {
        Some(ImageFormat::Webp)
    } else {
        None
    }
}

fn source_has_alpha_channel(bytes: &[u8]) -> bool {
    if bytes.len() >= 26 && bytes.starts_with(b"\x89PNG\r\n\x1a\n") && &bytes[12..16] == b"IHDR" {
        return matches!(bytes[25], 4 | 6);
    }
    if bytes.len() >= 30 && bytes.starts_with(b"BM") {
        return bytes[28] == 32 && bytes[29] == 0;
    }
    false
}

#[cfg(any(target_os = "android", target_os = "horizon"))]
fn is_png(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a])
}

fn display_bytes(bytes: &[u8]) -> String {
    let mut out = String::new();
    for &b in bytes {
        if (0x20..0x7f).contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("\\x{b:02x}"));
        }
    }
    out
}

fn movie_cache_key(asset: &[u8], frame: u32) -> Vec<u8> {
    let mut key = Vec::with_capacity(asset.len() + 8);
    key.extend_from_slice(b"\x00ymv\x00");
    key.extend_from_slice(asset);
    key.push(0);
    key.extend_from_slice(&frame.to_le_bytes());
    key
}

#[must_use]
pub fn trim_bounds_of(tex: &Texture, mask: i64) -> Option<(u32, u32, u32, u32)> {
    let (w, h) = (tex.width, tex.height);
    if w == 0 || h == 0 {
        return None;
    }
    let row_clear = |y: u32| -> bool {
        let row = (y as usize) * (w as usize) * 4;
        (0..w as usize).all(|x| tex.rgba[row + x * 4 + 3] == 0)
    };
    let col_clear = |x: u32| -> bool {
        (0..h as usize).all(|y| tex.rgba[(y * (w as usize) + x as usize) * 4 + 3] == 0)
    };
    let (mut top, mut bottom, mut left, mut right) = (0u32, 0u32, 0u32, 0u32);
    if mask & 8 != 0 {
        while top < h && row_clear(top) {
            top += 1;
        }
    }
    if mask & 4 != 0 {
        while bottom < h - top && row_clear(h - 1 - bottom) {
            bottom += 1;
        }
    }
    if mask & 2 != 0 {
        while left < w && col_clear(left) {
            left += 1;
        }
    }
    if mask & 1 != 0 {
        while right < w - left && col_clear(w - 1 - right) {
            right += 1;
        }
    }
    let new_w = w.saturating_sub(left + right);
    let new_h = h.saturating_sub(top + bottom);
    if new_w == 0 || new_h == 0 {
        return None;
    }
    Some((left, top, left + new_w - 1, top + new_h - 1))
}
