use super::*;

#[derive(Clone, Debug)]
pub struct EngineOptions {
    pub backend: Backend,
    pub entry: String,
    pub record_events: bool,
    pub fps: u32,

    pub local_time: Option<yu_vm::HostLocalTime>,
    pub debug_mode: bool,
    pub screen_color: u32,
    pub dx_mode: u32,
    pub os_sound: bool,
    pub media_readonly: bool,

    pub reconcile: bool,

    pub save_root: Option<std::path::PathBuf>,

    pub math3d_position_scale: Option<f64>,

    pub gpu_context: Option<yu_render::wgpu::GpuContext>,

    pub font_bytes: Vec<Vec<u8>>,

    pub warm_text: bool,

    pub render: bool,

    pub tuning: yu_render::core::RenderTuning,

    pub gpu_backend: GpuBackend,

    pub gpu_adapter: Option<String>,

    pub path_overrides: HostPathOverrides,

    pub font: FontChoice,

    pub font_lock: bool,

    pub script_key: Option<[u8; 4]>,

    pub save_codec: Option<yu_format::save::yssd::BlockCodec>,

    pub with_icon: bool,

    pub patch: crate::patch::PatchSelection,

    pub translate: Option<std::path::PathBuf>,

    pub true_names: bool,

    pub movie_backend: yu_vm::event::MovieBackend,

    pub movie_external_factory: Option<yu_vm::event::MovieHostFactory>,

    pub compat: CompatMode,
}

impl Default for EngineOptions {
    fn default() -> Self {
        Self {
            render: true,
            tuning: yu_render::core::RenderTuning::default(),
            gpu_backend: GpuBackend::Auto,
            gpu_adapter: None,
            backend: Backend::Soft,
            entry: "SYSTEM_START".to_string(),
            record_events: false,
            fps: 60,
            local_time: None,
            debug_mode: false,
            screen_color: 32,
            dx_mode: 0,
            os_sound: true,
            media_readonly: false,
            reconcile: false,
            save_root: None,
            math3d_position_scale: None,
            gpu_context: None,
            font_bytes: Vec::new(),
            warm_text: false,
            path_overrides: HostPathOverrides::default(),
            font: FontChoice::Script,
            font_lock: false,
            script_key: None,
            save_codec: None,
            with_icon: false,
            patch: crate::patch::PatchSelection::default(),
            translate: None,
            true_names: false,
            movie_backend: yu_vm::event::MovieBackend::Auto,
            movie_external_factory: None,
            compat: CompatMode::Auto,
        }
    }
}

impl EngineOptions {
    pub fn frame_ms(&self) -> u32 {
        match 1000u32.checked_div(self.fps) {
            Some(value) => value.max(1),
            None => 16,
        }
    }
}
