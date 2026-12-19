mod run;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::Mutex;

pub(super) use run::boot;
use yu_gfx::GfxState;
use yu_gfx::SizeU32;
use yu_gfx::TextureRef;
use yu_gfx::TextureSampler;
use yu_gfx::Viewport;
use yu_render::core::RenderReport;
use yu_render::core::TextureStore;
use yu_render::wgpu::DeviceOptions;
use yu_save::SaveHost;
use yu_sound::SoundState;
use yu_vm::Vm;

use crate::Failure;
use crate::engine::EngineOptions;
use crate::engine::trace::TraceSink;
use crate::host_paths::HostPathOverrides;
use crate::host_paths::PlatformHome as HostPlatformHome;
use crate::project::Project;

pub(super) struct BootBundle {
    pub(super) vm: Vm,
    pub(super) trace: Option<TraceSink>,
    pub(super) state: Rc<RefCell<GfxState>>,
    pub(super) sound: Option<Arc<Mutex<SoundState>>>,
    pub(super) save_host: Option<SaveHost>,
    pub(super) viewport: Viewport,
    pub(super) probe_order: Vec<yu_gfx::ImageFormat>,
    pub(super) capture_bridge: Option<crate::capture::SharedCapture>,
    pub(super) identity: crate::identity::Identity,

    pub(super) display: yu_format::text::DisplayConfig,

    pub(super) patch_font: Option<crate::patch::PatchFont>,

    pub(super) uif: Option<crate::uif::UifProfile>,

    pub(super) font_fallback: bool,
}

pub(super) struct StoreSampler {
    pub(super) store: Rc<RefCell<TextureStore>>,
}

impl StoreSampler {
    pub(super) fn with_texture<T>(
        &mut self,
        texture: &TextureRef,
        read: impl FnOnce(&yu_gfx::surface::Texture) -> T,
    ) -> Option<T> {
        let mut store = self.store.borrow_mut();
        let texture = store.resolve_ref(texture).ok()?;
        Some(read(texture))
    }

    pub(super) fn resolve_size(&mut self, texture: &TextureRef) -> Option<(u32, u32)> {
        self.with_texture(texture, |texture| (texture.width, texture.height))
    }

    pub(super) fn resolve_pixel(&mut self, texture: &TextureRef, x: i64, y: i64) -> Option<[u8; 4]> {
        if x < 0 || y < 0 {
            return None;
        }
        self.with_texture(texture, |texture| texture.pixel(x as u32, y as u32))?
    }
}

impl TextureSampler for StoreSampler {
    fn size(&mut self, texture: &TextureRef) -> Option<SizeU32> {
        let (width, height) = self.resolve_size(texture)?;
        Some(SizeU32 { width, height })
    }

    fn sample(&mut self, texture: &TextureRef, x: i64, y: i64) -> Option<[u8; 4]> {
        self.resolve_pixel(texture, x, y)
    }
}

pub(super) fn resolve_math3d_scale(opts: &EngineOptions, project: &Project) -> f64 {
    if let Some(scale) = opts.math3d_position_scale {
        return scale;
    }
    match crate::math3d_scale::detect(project.root()) {
        Some((scale, path)) => {
            log::info!(
                target: "yu-cli::engine",
                "math3d: auto-detected position scale {scale} ({})",
                path.display()
            );
            scale
        }
        None => 1.0,
    }
}

pub(super) fn compare_reports(soft: &RenderReport, wgpu: &RenderReport) -> Result<(), Failure> {
    let fields = [
        ("layers", soft.layers as i64, wgpu.layers as i64),
        ("visible_layers", soft.visible_layers as i64, wgpu.visible_layers as i64),
        ("passes", soft.passes as i64, wgpu.passes as i64),
        (
            "offscreen_passes",
            soft.offscreen_passes as i64,
            wgpu.offscreen_passes as i64,
        ),
        ("ops_total", soft.ops_total as i64, wgpu.ops_total as i64),
        ("ops_drawn", soft.ops_drawn as i64, wgpu.ops_drawn as i64),
        (
            "skipped_ops_total",
            soft.skipped_ops_total as i64,
            wgpu.skipped_ops_total as i64,
        ),
    ];
    let mut diffs = Vec::new();
    for (name, left, right) in fields {
        if left != right {
            diffs.push(format!("{name}: soft={left} wgpu={right}"));
        }
    }
    if diffs.is_empty() {
        Ok(())
    } else {
        Err(Failure::runtime(format!(
            "backend counts disagree (exit 2): {}",
            diffs.join("; ")
        )))
    }
}

pub(super) fn push_history(history: &mut VecDeque<f64>, value: f64) {
    if history.len() == 120 {
        history.pop_front();
    }
    history.push_back(value);
}

pub(super) fn average(history: &VecDeque<f64>) -> f64 {
    if history.is_empty() {
        return 0.0;
    }
    history.iter().sum::<f64>() / history.len() as f64
}

pub(super) fn device_options(opts: &EngineOptions) -> DeviceOptions {
    DeviceOptions {
        backends: opts.gpu_backend.backends(),
        adapter_name: opts
            .gpu_adapter
            .as_ref()
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty()),
        ..DeviceOptions::default()
    }
}

pub(super) fn host_paths(save_root: &std::path::Path, overrides: &HostPathOverrides) -> yu_vm::vm::HostPaths {
    crate::host_paths::resolve_host_paths(save_root, overrides, &HostPlatformHome::resolve())
}

pub(super) fn read_save_path_type(root: &std::path::Path, aux: &std::path::Path) -> u32 {
    for dir in [root, aux] {
        if let Ok(bytes) = std::fs::read(dir.join("yssfs.dat")) {
            return yu_format::save::yssfs::save_path_type(&bytes);
        }
    }
    0
}

pub(super) fn detect_block_codec(root: &std::path::Path) -> yu_format::save::yssd::BlockCodec {
    if root.join("YSSnp.dll").is_file() {
        yu_format::save::yssd::BlockCodec::Snappy
    } else {
        yu_format::save::yssd::BlockCodec::Zlib
    }
}

pub fn detect_save_container_version(root: &std::path::Path) -> Option<u32> {
    const MAGIC_CMP: [u8; 6] = [0x81, 0xfa, b'Y', b'S', b'S', b'D'];
    const WINDOW: usize = 96;
    const MAX_EXE_BYTES: u64 = 64 * 1024 * 1024;
    let mut exes: Vec<(u64, std::path::PathBuf)> = std::fs::read_dir(root)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .is_some_and(|ext| ext.to_string_lossy().eq_ignore_ascii_case("exe"))
                && !crate::patch::is_helper_exe(path)
        })
        .filter_map(|path| {
            let len = path.metadata().ok()?.len();
            (len > 0 && len <= MAX_EXE_BYTES).then_some((len, path))
        })
        .collect();
    exes.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    for (_, path) in exes {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let mut candidates = Vec::new();
        let mut at = 0usize;
        while let Some(found) = find_subslice(&bytes[at..], &MAGIC_CMP) {
            let start = at + found + MAGIC_CMP.len();
            let end = (start + WINDOW).min(bytes.len());
            if let Some(version) = first_version_cmp(&bytes[start..end]) {
                candidates.push(version);
            }
            at = start;
        }
        if candidates.is_empty() {
            continue;
        }
        let first = candidates[0];
        if candidates.iter().all(|&version| version == first) {
            log::debug!(
                target: "yu-engine::save",
                "save container version {first:#x} from {}",
                path.display()
            );
            return Some(first);
        }
    }
    None
}

pub fn first_version_cmp(window: &[u8]) -> Option<u32> {
    let read = |at: usize| u32::from_le_bytes([window[at], window[at + 1], window[at + 2], window[at + 3]]);
    let mut at = 0usize;
    while at < window.len() {
        let imm = match window[at] {
            0x81 if at + 6 <= window.len() && matches!(window[at + 1], 0xfa | 0xf9 | 0xfe | 0xff | 0xfb | 0xfd) => {
                Some(read(at + 2))
            }

            0x3d if at + 5 <= window.len() => Some(read(at + 1)),
            _ => None,
        };

        if let Some(version) = imm.filter(|version| (0x10..=0xffff).contains(version)) {
            return Some(version);
        }
        at += 1;
    }
    None
}

pub(super) fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|window| window == needle)
}
