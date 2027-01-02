mod budget;

mod decode;
mod frame;
mod load;
mod movie;
mod paths;
mod prefetch;
pub(crate) mod preload;
mod residency;
mod store;

pub use decode::decode_asset;
pub use decode::decode_bmp32_bgra;
pub use decode::decode_dimensions;
pub use paths::has_extension;
pub use paths::known_extension_format;
pub use paths::last_component;
pub use prefetch::PrefetchStats;
pub use residency::AssetResidency;
pub(crate) use residency::Residency;
use rustc_hash::FxHashMap;
#[cfg(feature = "backend-wgpu")]
use rustc_hash::FxHashSet;
pub use store::TextureStore;
use yu_diag::Boundary;
use yu_diag::Diag;
use yu_diag::Severity;
pub use yu_gfx::Pixels;
#[cfg(feature = "backend-wgpu")]
use yu_gfx::TextureRef;
pub use yu_gfx::surface::Texture;
use yu_vfs::LookupKey;

pub const SOLID_BLACK_PX: [u8; 4] = [0, 0, 0, 255];
pub const SOLID_EMPTY: [u8; 4] = [0, 0, 0, 0];
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetIssue {
    pub key: Vec<u8>,
    pub code: String,
    pub detail: String,
}
impl AssetIssue {}
const MAX_FAILED_CACHE_ENTRIES: usize = 4096;
type CacheKey = std::rc::Rc<[u8]>;
pub(crate) struct Cached {
    result: Result<yu_gfx::Pixels, Diag>,
}
struct Entry {
    cached: Cached,
    bytes: usize,
    used: u64,
    inserted: u64,
    touched_frame: u64,
    alpha_channel: bool,
    issue: Option<std::rc::Rc<AssetIssue>>,
}
struct PrefetchJob {
    key: Vec<u8>,
    lookup: LookupKey,
}
enum PrefetchOutcome {
    Decoded(Result<Texture, String>, bool),
    ReadFailed,
}
struct PrefetchDone {
    key: Vec<u8>,
    outcome: PrefetchOutcome,
    decode_us: u64,
}
struct Prefetched {
    tex: yu_gfx::Pixels,
    used: u64,
    alpha_channel: bool,
}
pub struct PrefetchWorker {
    jobs: Vec<std::sync::mpsc::Sender<PrefetchJob>>,
    done: std::sync::mpsc::Receiver<PrefetchDone>,
    handles: Vec<std::thread::JoinHandle<()>>,
    next_worker: usize,
    pub pending: FxHashMap<Vec<u8>, usize>,
}
impl Drop for PrefetchWorker {
    fn drop(&mut self) {
        self.jobs.clear();
        for handle in self.handles.drain(..) {
            let _ = handle.join();
        }
    }
}
const PREFETCH_MAX_PENDING: usize = 128;
pub(crate) const PREFETCH_IN_FLIGHT_RESERVE_BYTES: usize = 1024 * 1024;
const PREFETCH_WORKER_THREADS: usize = 3;
#[derive(Clone)]
pub enum MovieSlot {
    Missing,
    Ready {
        path: Vec<u8>,
        container: std::rc::Rc<yu_format::movie::ymv::DecryptedYmv>,
    },

    Indexed {
        path: Vec<u8>,
        lookup: LookupKey,
        index: std::rc::Rc<yu_format::movie::ymv::YmvIndex>,
    },

    Broken {
        path: Vec<u8>,
        code: String,
        detail: String,
    },
}
#[cfg(feature = "backend-wgpu")]
fn live_asset_keys(frame: &yu_gfx::CompositorFrame) -> FxHashSet<&[u8]> {
    use yu_gfx::Op;

    fn add_texture<'a>(out: &mut FxHashSet<&'a [u8]>, texture: &'a TextureRef) {
        if let TextureRef::Asset(key) = texture {
            out.insert(&key[..]);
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
            }
        }
    }
    out
}
fn movie_frame_error(asset: &[u8], frame: u32, frames: u32) -> Cached {
    Cached {
        result: Err(Diag::recoverable(MOVIE, Boundary::Data)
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
pub(crate) const ALPHA_HEADER_BYTES: usize = 64;

fn source_has_alpha_channel(bytes: &[u8]) -> bool {
    if bytes.len() >= 26 && bytes.starts_with(b"\x89PNG\r\n\x1a\n") && &bytes[12..16] == b"IHDR" {
        return matches!(bytes[25], 4 | 6);
    }
    if bytes.len() >= 30 && bytes.starts_with(b"BM") {
        return bytes[28] == 32 && bytes[29] == 0;
    }
    false
}
pub(super) fn is_png(bytes: &[u8]) -> bool {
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

pub const MISSING: &str = "asset.missing";
pub const DECODE: &str = "asset.decode";
pub const UNSUPPORTED: &str = "asset.unsupported";
pub const MOVIE: &str = "asset.movie";
