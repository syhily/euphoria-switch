use yu_diag::Diag;
use yu_format::text::CodecConfig;
use yu_format::text::DisplayConfig;
pub use yu_model::clock::HostLocalTime;

#[derive(Clone, Debug)]
pub struct BootConfig {
    pub entry_label: String,
    pub fps: u32,
    pub start_ms: u32,
    pub local_time: Option<HostLocalTime>,
    pub frame_ms: u32,
    pub script_key: [u8; 4],
    pub debug_mode: bool,
    pub argv: Vec<Vec<u8>>,
    pub screen_color: u32,
    pub paths: HostPaths,
    pub save_root: Option<std::path::PathBuf>,
    pub system_root: Option<std::path::PathBuf>,
    pub media_readonly: bool,
    pub os_sound: bool,
    pub dx_mode: u32,
    pub window_init_pos: i64,
    pub save_path_type: i64,
    pub disk_free_bytes: Option<u64>,
    pub rng_seed: u32,
    pub math3d_position_scale: f64,
    pub yscf_lenient: bool,
    pub record_events: bool,
    pub codecs: CodecConfig,
    pub display: DisplayConfig,
    pub translation: Option<crate::translation::TranslationTable>,
}

#[derive(Clone, Debug, Default)]
pub struct HostPaths {
    pub system_path: Option<Vec<u8>>,
    pub save_path: Option<Vec<u8>>,
    pub appdata_path: Option<Vec<u8>>,
    pub personal_path: Option<Vec<u8>>,
    pub project_path: Option<Vec<u8>>,
}

impl Default for BootConfig {
    fn default() -> Self {
        Self {
            entry_label: "SYSTEM_START".to_string(),
            fps: 60,
            start_ms: 0,
            local_time: None,
            frame_ms: 16,
            script_key: yu_model::tables::DEFAULT_SCRIPT_KEY,
            debug_mode: false,
            argv: Vec::new(),
            screen_color: 32,
            paths: HostPaths::default(),
            save_root: None,
            system_root: None,
            media_readonly: false,
            os_sound: true,
            dx_mode: 0,
            window_init_pos: 0,
            save_path_type: 0,
            disk_free_bytes: None,
            rng_seed: 5489,
            math3d_position_scale: 1.0,
            yscf_lenient: false,
            record_events: true,
            codecs: CodecConfig::default(),
            display: DisplayConfig::default(),
            translation: None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum VmError {
    Fatal(Diag),
    Diag(Diag),
}

#[derive(Clone, Debug, PartialEq)]
pub struct MoviePlayerState {
    pub file: Option<Vec<u8>>,
    pub playing: bool,
    pub geometry: yu_model::event::MovieGeometry,
    pub volume: i64,
}

impl Default for MoviePlayerState {
    fn default() -> Self {
        Self {
            file: None,
            playing: false,
            geometry: yu_model::event::MovieGeometry::default(),
            volume: 256,
        }
    }
}

impl From<Diag> for VmError {
    fn from(d: Diag) -> Self {
        if matches!(d.severity, yu_diag::Severity::Fatal) {
            VmError::Fatal(d)
        } else {
            VmError::Diag(d)
        }
    }
}

impl std::fmt::Display for VmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VmError::Fatal(d) | VmError::Diag(d) => write!(f, "{d}"),
        }
    }
}

impl std::error::Error for VmError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            VmError::Fatal(d) | VmError::Diag(d) => Some(d),
        }
    }
}
