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
        &self,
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
